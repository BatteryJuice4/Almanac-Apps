//! An xz (LZMA2) decoder for the clusters of ZIM files made before 2021: our own, from the
//! xz file format's specification (tukaani.org/xz/xz-file-format.txt) and the LZMA
//! decoder's description in the LZMA SDK's `lzma-specification.txt` (public domain).
//!
//! It keeps everything it has unpacked (a cluster is a few MB at most, and the app reads
//! from its start), so the dictionary is simply the output so far. Only the LZMA2 filter
//! is supported (no BCJ or delta: ZIM files don't use them); checks are skipped.
use alloc::vec::Vec;

/// Where the packed bytes come from, a byte at a time (`None` at the end or on an error).
pub trait Input {
    fn byte(&mut self) -> Option<u8>;
}

#[derive(Debug, PartialEq)]
pub enum XzError {
    /// Not an xz stream, or damaged.
    Corrupt,
    /// A filter other than LZMA2.
    Filter,
    /// The packed data ended early.
    Truncated,
}

type R<T> = Result<T, XzError>;

const STATES: usize = 12;
const POS_STATES: usize = 16; // pb is at most 4
const LEN_LOW: usize = 8;
const LEN_HIGH: usize = 256;
const ALIGN: usize = 16;
const FULL_DISTANCES: usize = 128;
const END_POS_MODEL: u32 = 14;

struct LenDec {
    choice: u16,
    choice2: u16,
    low: [[u16; LEN_LOW]; POS_STATES],
    mid: [[u16; LEN_LOW]; POS_STATES],
    high: [u16; LEN_HIGH],
}

impl LenDec {
    fn new() -> LenDec {
        LenDec { choice: 1024, choice2: 1024, low: [[1024; LEN_LOW]; POS_STATES], mid: [[1024; LEN_LOW]; POS_STATES], high: [1024; LEN_HIGH] }
    }
}

struct Rc {
    range: u32,
    code: u32,
    /// Packed bytes left in this chunk.
    left: usize,
}

/// The LZMA state that lives across LZMA2 chunks.
struct Lzma {
    lc: u32,
    lp: u32,
    pb: u32,
    state: usize,
    reps: [u32; 4],
    is_match: [u16; STATES * POS_STATES],
    is_rep: [u16; STATES],
    is_rep0: [u16; STATES],
    is_rep1: [u16; STATES],
    is_rep2: [u16; STATES],
    is_rep0_long: [u16; STATES * POS_STATES],
    pos_slot: [[u16; 64]; 4],
    pos_special: [u16; 1 + FULL_DISTANCES - END_POS_MODEL as usize],
    align: [u16; ALIGN],
    len: LenDec,
    rep_len: LenDec,
    literal: Vec<u16>,
}

impl Lzma {
    fn new() -> Lzma {
        Lzma {
            lc: 3,
            lp: 0,
            pb: 2,
            state: 0,
            reps: [0; 4],
            is_match: [1024; STATES * POS_STATES],
            is_rep: [1024; STATES],
            is_rep0: [1024; STATES],
            is_rep1: [1024; STATES],
            is_rep2: [1024; STATES],
            is_rep0_long: [1024; STATES * POS_STATES],
            pos_slot: [[1024; 64]; 4],
            pos_special: [1024; 1 + FULL_DISTANCES - END_POS_MODEL as usize],
            align: [1024; ALIGN],
            len: LenDec::new(),
            rep_len: LenDec::new(),
            literal: Vec::new(),
        }
    }

    fn reset(&mut self) {
        let (lc, lp, pb) = (self.lc, self.lp, self.pb);
        let lit = core::mem::take(&mut self.literal);
        *self = Lzma::new();
        self.lc = lc;
        self.lp = lp;
        self.pb = pb;
        self.literal = lit;
        self.literal.clear();
        self.literal.resize(0x300usize << (lc + lp), 1024);
    }
}

/// An xz stream being unpacked.
pub struct XzDec {
    /// Everything unpacked so far.
    pub out: Vec<u8>,
    /// Where the last dictionary reset was (distances may not reach before it).
    dict_start: usize,
    lz: Lzma,
    stage: Stage,
    check_size: usize,
    /// Bytes of the current block read so far (for its padding).
    block_bytes: usize,
    /// The LZMA chunk being unpacked: its bytes still to come.
    chunk_left: usize,
    rc: Rc,
    /// A match cut short by the end of what was asked for: (distance, bytes left).
    pending: (usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    StreamHeader,
    BlockHeader,
    Chunk,
    InLzma,
    Done,
}

impl Default for XzDec {
    fn default() -> Self {
        XzDec::new()
    }
}

impl XzDec {
    pub fn new() -> XzDec {
        XzDec {
            out: Vec::new(),
            dict_start: 0,
            lz: Lzma::new(),
            stage: Stage::StreamHeader,
            check_size: 0,
            block_bytes: 0,
            chunk_left: 0,
            rc: Rc { range: 0, code: 0, left: 0 },
            pending: (0, 0),
        }
    }

    /// Whether the stream has ended.
    pub fn done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// Unpacks until `out` holds at least `want` bytes or the stream ends.
    pub fn fill(&mut self, inp: &mut dyn Input, want: usize) -> R<()> {
        while self.out.len() < want {
            match self.stage {
                Stage::Done => return Ok(()),
                Stage::StreamHeader => self.stream_header(inp)?,
                Stage::BlockHeader => self.block_header(inp)?,
                Stage::Chunk => self.chunk(inp)?,
                Stage::InLzma => self.lzma(inp, want)?,
            }
        }
        Ok(())
    }

    fn take(&mut self, inp: &mut dyn Input) -> R<u8> {
        self.block_bytes += 1;
        inp.byte().ok_or(XzError::Truncated)
    }

    fn stream_header(&mut self, inp: &mut dyn Input) -> R<()> {
        let mut h = [0u8; 12];
        for b in h.iter_mut() {
            *b = inp.byte().ok_or(XzError::Truncated)?;
        }
        if h[..6] != [0xFD, b'7', b'z', b'X', b'Z', 0] || h[6] != 0 {
            return Err(XzError::Corrupt);
        }
        // the check's size by its type (xz-file-format 3.4: 0, 4, 8, 16, 32, 64 by threes)
        self.check_size = [0, 4, 4, 4, 8, 8, 8, 16, 16, 16, 32, 32, 32, 64, 64, 64][(h[7] & 0x0F) as usize];
        self.stage = Stage::BlockHeader;
        Ok(())
    }

    fn block_header(&mut self, inp: &mut dyn Input) -> R<()> {
        let first = inp.byte().ok_or(XzError::Truncated)?;
        if first == 0 {
            // the index: no more blocks
            self.stage = Stage::Done;
            return Ok(());
        }
        let size = (first as usize + 1) * 4;
        let mut h = Vec::with_capacity(size);
        h.push(first);
        for _ in 1..size {
            h.push(inp.byte().ok_or(XzError::Truncated)?);
        }
        let flags = h[1];
        let mut i = 2;
        let varint = |h: &[u8], i: &mut usize| -> R<u64> {
            let mut v = 0u64;
            for s in 0..9 {
                let b = *h.get(*i).ok_or(XzError::Corrupt)?;
                *i += 1;
                v |= ((b & 0x7F) as u64) << (7 * s);
                if b & 0x80 == 0 {
                    return Ok(v);
                }
            }
            Err(XzError::Corrupt)
        };
        if flags & 0x40 != 0 {
            varint(&h, &mut i)?;
        }
        if flags & 0x80 != 0 {
            varint(&h, &mut i)?;
        }
        let filters = (flags & 3) + 1;
        for f in 0..filters {
            let id = varint(&h, &mut i)?;
            let props = varint(&h, &mut i)? as usize;
            if f + 1 < filters || id != 0x21 {
                return Err(XzError::Filter);
            }
            i += props;
        }
        if i > size - 4 {
            return Err(XzError::Corrupt);
        }
        self.block_bytes = size;
        self.stage = Stage::Chunk;
        Ok(())
    }

    fn chunk(&mut self, inp: &mut dyn Input) -> R<()> {
        let c = self.take(inp)?;
        if c == 0 {
            // the block's end: padding to 4 bytes, then its check
            while self.block_bytes % 4 != 0 {
                self.take(inp)?;
            }
            for _ in 0..self.check_size {
                inp.byte().ok_or(XzError::Truncated)?;
            }
            self.stage = Stage::BlockHeader;
            return Ok(());
        }
        if c == 1 || c == 2 {
            if c == 1 {
                self.dict_start = self.out.len();
            }
            let n = ((self.take(inp)? as usize) << 8 | self.take(inp)? as usize) + 1;
            for _ in 0..n {
                let b = self.take(inp)?;
                self.out.push(b);
            }
            return Ok(());
        }
        if c < 0x80 {
            return Err(XzError::Corrupt);
        }
        let unpacked = (((c & 0x1F) as usize) << 16 | (self.take(inp)? as usize) << 8 | self.take(inp)? as usize) + 1;
        let packed = ((self.take(inp)? as usize) << 8 | self.take(inp)? as usize) + 1;
        let reset = (c >> 5) & 3;
        if reset == 3 {
            self.dict_start = self.out.len();
        }
        if reset >= 2 {
            let mut d = self.take(inp)? as u32;
            if d >= 9 * 5 * 5 {
                return Err(XzError::Corrupt);
            }
            self.lz.lc = d % 9;
            d /= 9;
            self.lz.lp = d % 5;
            self.lz.pb = d / 5;
            if self.lz.lc + self.lz.lp > 4 {
                return Err(XzError::Corrupt);
            }
        }
        if reset >= 1 {
            self.lz.reset();
        } else if self.lz.literal.is_empty() {
            return Err(XzError::Corrupt);
        }
        // the range decoder starts again with each chunk
        if packed < 5 {
            return Err(XzError::Corrupt);
        }
        let mut code = 0u32;
        let z = self.take(inp)?;
        if z != 0 {
            return Err(XzError::Corrupt);
        }
        for _ in 0..4 {
            code = code << 8 | self.take(inp)? as u32;
        }
        self.rc = Rc { range: 0xFFFF_FFFF, code, left: packed - 5 };
        self.chunk_left = unpacked;
        self.stage = Stage::InLzma;
        Ok(())
    }

    // ---- the range decoder ----

    #[inline]
    fn normalize(&mut self, inp: &mut dyn Input) -> R<()> {
        if self.rc.range < 1 << 24 {
            if self.rc.left == 0 {
                return Err(XzError::Corrupt);
            }
            self.rc.left -= 1;
            self.block_bytes += 1;
            let b = inp.byte().ok_or(XzError::Truncated)?;
            self.rc.range <<= 8;
            self.rc.code = self.rc.code << 8 | b as u32;
        }
        Ok(())
    }

    #[inline]
    fn bit(&mut self, inp: &mut dyn Input, p: &mut u16) -> R<u32> {
        let bound = (self.rc.range >> 11) * *p as u32;
        let b = if self.rc.code < bound {
            self.rc.range = bound;
            *p += (2048 - *p) >> 5;
            0
        } else {
            self.rc.range -= bound;
            self.rc.code -= bound;
            *p -= *p >> 5;
            1
        };
        self.normalize(inp)?;
        Ok(b)
    }

    fn direct(&mut self, inp: &mut dyn Input, n: u32) -> R<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            self.rc.range >>= 1;
            self.rc.code = self.rc.code.wrapping_sub(self.rc.range);
            let t = 0u32.wrapping_sub(self.rc.code >> 31);
            self.rc.code = self.rc.code.wrapping_add(self.rc.range & t);
            if self.rc.code == self.rc.range {
                return Err(XzError::Corrupt);
            }
            self.normalize(inp)?;
            v = (v << 1).wrapping_add(t.wrapping_add(1));
        }
        Ok(v)
    }

    fn tree(&mut self, inp: &mut dyn Input, probs: &mut [u16], bits: u32) -> R<u32> {
        let mut m = 1usize;
        for _ in 0..bits {
            m = (m << 1) + self.bit(inp, &mut probs[m])? as usize;
        }
        Ok(m as u32 - (1 << bits))
    }

    fn tree_rev(&mut self, inp: &mut dyn Input, probs: &mut [u16], bits: u32) -> R<u32> {
        let mut m = 1usize;
        let mut sym = 0u32;
        for i in 0..bits {
            let b = self.bit(inp, &mut probs[m])?;
            m = (m << 1) + b as usize;
            sym |= b << i;
        }
        Ok(sym)
    }

    fn length(&mut self, inp: &mut dyn Input, rep: bool, pos_state: usize) -> R<usize> {
        // the decoder is moved out for the borrow and put back
        let mut l = core::mem::replace(if rep { &mut self.lz.rep_len } else { &mut self.lz.len }, LenDec::new());
        let r = (|| {
            if self.bit(inp, &mut l.choice)? == 0 {
                return Ok(self.tree(inp, &mut l.low[pos_state], 3)? as usize);
            }
            if self.bit(inp, &mut l.choice2)? == 0 {
                return Ok(8 + self.tree(inp, &mut l.mid[pos_state], 3)? as usize);
            }
            Ok(16 + self.tree(inp, &mut l.high, 8)? as usize)
        })();
        *(if rep { &mut self.lz.rep_len } else { &mut self.lz.len }) = l;
        Ok(r? + 2)
    }

    fn distance(&mut self, inp: &mut dyn Input, len: usize) -> R<u32> {
        let ls = (len - 2).min(3);
        let mut slots = core::mem::replace(&mut self.lz.pos_slot[ls], [0; 64]);
        let slot = self.tree(inp, &mut slots, 6);
        self.lz.pos_slot[ls] = slots;
        let slot = slot?;
        if slot < 4 {
            return Ok(slot);
        }
        let direct = (slot >> 1) - 1;
        let mut dist = (2 | (slot & 1)) << direct;
        if slot < END_POS_MODEL {
            let base = (dist - slot) as usize;
            let mut ps = core::mem::replace(&mut self.lz.pos_special, [0; 1 + FULL_DISTANCES - END_POS_MODEL as usize]);
            let r = self.tree_rev(inp, &mut ps[base..], direct);
            self.lz.pos_special = ps;
            dist += r?;
        } else {
            dist += self.direct(inp, direct - 4)? << 4;
            let mut al = self.lz.align;
            let r = self.tree_rev(inp, &mut al, 4);
            self.lz.align = al;
            dist += r?;
        }
        Ok(dist)
    }

    fn copy(&mut self, dist: usize, n: usize) -> usize {
        // as much of the match as the chunk allows; the rest waits in `pending`
        let n = n.min(self.chunk_left);
        let start = self.out.len() - dist - 1;
        for k in 0..n {
            let b = self.out[start + k];
            self.out.push(b);
        }
        self.chunk_left -= n;
        n
    }

    fn lzma(&mut self, inp: &mut dyn Input, want: usize) -> R<()> {
        if self.pending.1 > 0 {
            let (d, n) = self.pending;
            let done = self.copy(d, n);
            self.pending.1 = n - done;
        }
        while self.chunk_left > 0 && self.out.len() < want {
            let pos = self.out.len() - self.dict_start;
            let pb_mask = (1usize << self.lz.pb) - 1;
            let ps = pos & pb_mask;
            let st = self.lz.state;
            let mut p = self.lz.is_match[st * POS_STATES + ps];
            let m = self.bit(inp, &mut p)?;
            self.lz.is_match[st * POS_STATES + ps] = p;
            if m == 0 {
                self.literal(inp, pos)?;
                continue;
            }
            let mut p = self.lz.is_rep[st];
            let rep = self.bit(inp, &mut p)?;
            self.lz.is_rep[st] = p;
            let len;
            if rep == 0 {
                len = self.length(inp, false, ps)?;
                self.lz.state = if st < 7 { 7 } else { 10 };
                let d = self.distance(inp, len)?;
                if d == 0xFFFF_FFFF {
                    return Err(XzError::Corrupt); // LZMA2 has no end marks
                }
                self.lz.reps = [d, self.lz.reps[0], self.lz.reps[1], self.lz.reps[2]];
            } else {
                let mut p = self.lz.is_rep0[st];
                let r0 = self.bit(inp, &mut p)?;
                self.lz.is_rep0[st] = p;
                if r0 == 0 {
                    let mut p = self.lz.is_rep0_long[st * POS_STATES + ps];
                    let long = self.bit(inp, &mut p)?;
                    self.lz.is_rep0_long[st * POS_STATES + ps] = p;
                    if long == 0 {
                        self.lz.state = if st < 7 { 9 } else { 11 };
                        let d = self.lz.reps[0] as usize;
                        if d >= pos {
                            return Err(XzError::Corrupt);
                        }
                        self.copy(d, 1);
                        continue;
                    }
                } else {
                    let mut p = self.lz.is_rep1[st];
                    let r1 = self.bit(inp, &mut p)?;
                    self.lz.is_rep1[st] = p;
                    let d;
                    if r1 == 0 {
                        d = self.lz.reps[1];
                    } else {
                        let mut p = self.lz.is_rep2[st];
                        let r2 = self.bit(inp, &mut p)?;
                        self.lz.is_rep2[st] = p;
                        if r2 == 0 {
                            d = self.lz.reps[2];
                        } else {
                            d = self.lz.reps[3];
                            self.lz.reps[3] = self.lz.reps[2];
                        }
                        self.lz.reps[2] = self.lz.reps[1];
                    }
                    self.lz.reps[1] = self.lz.reps[0];
                    self.lz.reps[0] = d;
                }
                len = self.length(inp, true, ps)?;
                self.lz.state = if st < 7 { 8 } else { 11 };
            }
            let d = self.lz.reps[0] as usize;
            if d >= pos {
                return Err(XzError::Corrupt);
            }
            let done = self.copy(d, len);
            if done < len {
                self.pending = (d, len - done);
            }
        }
        if self.chunk_left == 0 {
            if self.pending.1 > 0 {
                return Err(XzError::Corrupt);
            }
            self.stage = Stage::Chunk;
        }
        Ok(())
    }

    fn literal(&mut self, inp: &mut dyn Input, pos: usize) -> R<()> {
        let lc = self.lz.lc;
        let prev = if pos > 0 { self.out[self.out.len() - 1] as usize } else { 0 };
        let lp_mask = (1usize << self.lz.lp) - 1;
        let base = 0x300 * (((pos & lp_mask) << lc) + (prev >> (8 - lc)));
        let mut probs = core::mem::take(&mut self.lz.literal);
        let r = (|| {
            let p = &mut probs[base..base + 0x300];
            let mut sym = 1usize;
            if self.lz.state >= 7 {
                let d = self.lz.reps[0] as usize;
                if d >= pos {
                    return Err(XzError::Corrupt);
                }
                let mut mb = self.out[self.out.len() - d - 1] as usize;
                while sym < 0x100 {
                    let mbit = (mb >> 7) & 1;
                    mb <<= 1;
                    let b = self.bit(inp, &mut p[((1 + mbit) << 8) + sym])? as usize;
                    sym = (sym << 1) | b;
                    if mbit != b {
                        break;
                    }
                }
            }
            while sym < 0x100 {
                sym = (sym << 1) | self.bit(inp, &mut p[sym])? as usize;
            }
            Ok(sym as u8)
        })();
        self.lz.literal = probs;
        self.out.push(r?);
        self.chunk_left -= 1;
        let s = self.lz.state;
        self.lz.state = if s < 4 { 0 } else if s < 10 { s - 3 } else { s - 6 };
        Ok(())
    }
}
