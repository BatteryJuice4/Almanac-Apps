//! Inflate (RFC 1951), for PNG files made elsewhere: a copy of `crates/bible/src/inflate.rs`
//! (our own small decoder; the OS's `os/inflate.c` does the same in C). Keep the two alike.

use alloc::vec::Vec;

/// Where the deflate data comes from: a buffer, or a store read in pieces.
trait Input {
    fn byte(&mut self) -> Option<u8>;
}

struct SliceIn<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Input for SliceIn<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }
}

/// Data fetched a piece at a time: `fetch(offset)` gives the bytes from there (empty or
/// `None` at the end).
struct FetchIn<'a> {
    buf: Vec<u8>,
    at: u32,
    pos: usize,
    fetch: &'a mut dyn FnMut(u32) -> Option<Vec<u8>>,
}

impl FetchIn<'_> {
    fn offset(&self) -> u32 {
        self.at + self.pos as u32
    }
}

impl Input for FetchIn<'_> {
    fn byte(&mut self) -> Option<u8> {
        if self.pos >= self.buf.len() {
            let next = self.offset();
            let d = (self.fetch)(next)?;
            if d.is_empty() {
                return None;
            }
            self.buf = d;
            self.at = next;
            self.pos = 0;
        }
        let b = self.buf[self.pos];
        self.pos += 1;
        Some(b)
    }
}

struct Bits<I: Input> {
    inp: I,
    bit: u32,
    nbits: u32,
}

impl<I: Input> Bits<I> {
    fn need(&mut self, n: u32) -> Option<u32> {
        while self.nbits < n {
            let b = self.inp.byte()? as u32;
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

    fn decode<I: Input>(&self, b: &mut Bits<I>) -> Option<u16> {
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

/// Decodes symbols until the block's end (true) or until the output holds `pause`
/// bytes (false: call again to go on).
fn codes<I: Input>(b: &mut Bits<I>, out: &mut Out, lit: &Huff, dist: &Huff, limit: usize, pause: usize) -> Result<bool, Stop> {
    loop {
        if out.buf.len() >= pause {
            return Ok(false);
        }
        let sym = lit.decode(b).ok_or(Stop::Bad)?;
        if sym < 256 {
            out.buf.push(sym as u8);
        } else if sym == 256 {
            return Ok(true);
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
    let mut b = Bits { inp: SliceIn { data, pos: 0 }, bit: 0, nbits: 0 };
    loop {
        let (last, mut cur) = header(&mut b)?;
        run_block(&mut b, out, &mut cur, limit, usize::MAX)?;
        if last {
            return Ok(());
        }
    }
}

/// A block being decoded.
enum Cur {
    /// Stored bytes still to copy.
    Stored(usize),
    Codes(Huff, Huff),
}

/// A block's header: whether it is the last, and how to decode it.
fn header<I: Input>(b: &mut Bits<I>) -> Result<(bool, Cur), Stop> {
    let last = b.need(1).ok_or(Stop::Bad)? == 1;
    let cur = match b.need(2).ok_or(Stop::Bad)? {
        0 => {
            b.bit = 0;
            b.nbits = 0; // to a byte boundary
            let mut h = [0u8; 4];
            for v in h.iter_mut() {
                *v = b.inp.byte().ok_or(Stop::Bad)?;
            }
            let len = u16::from_le_bytes([h[0], h[1]]) as usize;
            if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
                return Err(Stop::Bad);
            }
            Cur::Stored(len)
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
            Cur::Codes(Huff::new(&l).ok_or(Stop::Bad)?, Huff::new(&[5u8; 30]).ok_or(Stop::Bad)?)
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
                let sym = lencode.decode(b).ok_or(Stop::Bad)?;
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
            Cur::Codes(Huff::new(&lengths[..nlen]).ok_or(Stop::Bad)?, Huff::new(&lengths[nlen..]).ok_or(Stop::Bad)?)
        }
        _ => return Err(Stop::Bad),
    };
    Ok((last, cur))
}

/// Decodes a block until its end (true) or until the output holds `pause` bytes.
fn run_block<I: Input>(b: &mut Bits<I>, out: &mut Out, cur: &mut Cur, limit: usize, pause: usize) -> Result<bool, Stop> {
    match cur {
        Cur::Stored(left) => {
            while *left > 0 {
                if out.buf.len() >= pause {
                    return Ok(false);
                }
                out.buf.push(b.inp.byte().ok_or(Stop::Bad)?);
                *left -= 1;
                if out.done + out.buf.len() >= limit {
                    return Err(Stop::Full);
                }
                if out.buf.len() >= FLUSH {
                    out.flush()?;
                }
            }
            Ok(true)
        }
        Cur::Codes(lit, dist) => codes(b, out, lit, dist, limit, pause),
    }
}

/// Inflating a long file a step at a time, from data read in pieces: each `next` gives
/// about `want` new bytes (stopping inside a block if need be), keeping only the last
/// 32 KB and the block's codes between steps, so a whole Bible's file, zipped, needn't
/// be in memory.
pub struct Stream {
    pos: u32,
    bit: u32,
    nbits: u32,
    window: Vec<u8>,
    total: usize,
    /// The block being decoded and whether it is the last.
    cur: Option<(bool, Cur)>,
    finished: bool,
}

impl Default for Stream {
    fn default() -> Self {
        Stream::new()
    }
}

impl Stream {
    pub fn new() -> Stream {
        Stream { pos: 0, bit: 0, nbits: 0, window: Vec::new(), total: 0, cur: None, finished: false }
    }

    /// Whether the last block has been read.
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// The bytes inflated so far.
    pub fn total(&self) -> usize {
        self.total
    }

    /// The next bytes (empty once finished), or `None` if the data is damaged or the
    /// output passes `limit`. `fetch(offset)` gives the deflate data from an offset.
    pub fn next(&mut self, fetch: &mut dyn FnMut(u32) -> Option<Vec<u8>>, want: usize, limit: usize) -> Option<Vec<u8>> {
        if self.finished {
            return Some(Vec::new());
        }
        let keep = self.window.len();
        let mut buf = core::mem::take(&mut self.window);
        buf.reserve(want + 300);
        let mut out = Out { buf, done: self.total - keep, sink: None };
        let mut b = Bits { inp: FetchIn { buf: Vec::new(), at: self.pos, pos: 0, fetch }, bit: self.bit, nbits: self.nbits };
        let pause = keep + want.max(1);
        loop {
            if self.cur.is_none() {
                self.cur = Some(header(&mut b).ok()?);
            }
            let (last, cur) = self.cur.as_mut().unwrap();
            let last = *last;
            let ended = run_block(&mut b, &mut out, cur, limit.saturating_add(1), pause).ok()?;
            if out.done + out.buf.len() > limit {
                return None;
            }
            if ended {
                self.cur = None;
                if last {
                    self.finished = true;
                    break;
                }
            }
            if out.buf.len() >= pause {
                break;
            }
        }
        self.pos = b.inp.offset();
        self.bit = b.bit;
        self.nbits = b.nbits;
        let new = out.buf[keep..].to_vec();
        self.total += new.len();
        let from = out.buf.len().saturating_sub(WINDOW);
        out.buf.drain(..from);
        self.window = out.buf;
        Some(new)
    }
}
