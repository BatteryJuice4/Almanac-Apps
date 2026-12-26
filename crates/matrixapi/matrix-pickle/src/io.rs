// Licensed under the Apache License, Version 2.0 (see LICENSE). Added for the Almanac's copy:
// the few parts of std::io that matrix-pickle used, without std.

use alloc::vec::Vec;

/// Not enough bytes to read, or no room to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoError;

impl core::fmt::Display for IoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("unexpected end of the pickle")
    }
}

impl core::error::Error for IoError {}

/// A source of bytes (std::io::Read's `read_exact`).
pub trait Read {
    /// Fills `buf` entirely, or fails.
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), IoError>;
}

/// Somewhere bytes go (std::io::Write's `write` and `write_all`).
pub trait Write {
    /// Writes all of `buf`.
    fn write_all(&mut self, buf: &[u8]) -> Result<(), IoError>;
    /// Writes `buf`, returning how many bytes were written (all of them).
    fn write(&mut self, buf: &[u8]) -> Result<usize, IoError> {
        self.write_all(buf)?;
        Ok(buf.len())
    }
}

/// Reads a byte slice from the start (std::io::Cursor over `&[u8]`).
#[derive(Debug)]
pub struct Cursor<T> {
    inner: T,
    pos: usize,
}

impl<T> Cursor<T> {
    /// A cursor at the start of `inner`.
    pub fn new(inner: T) -> Self {
        Self { inner, pos: 0 }
    }
    /// What it was made from.
    pub fn into_inner(self) -> T {
        self.inner
    }
    /// How far it has read or written.
    pub fn position(&self) -> u64 {
        self.pos as u64
    }
    /// Moves to `pos`.
    pub fn set_position(&mut self, pos: u64) {
        self.pos = pos as usize;
    }
    /// What it reads from.
    pub fn get_ref(&self) -> &T {
        &self.inner
    }
}

impl<T: AsRef<[u8]>> Read for Cursor<T> {
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), IoError> {
        let src = self.inner.as_ref();
        let end = self.pos.checked_add(buf.len()).ok_or(IoError)?;
        if end > src.len() {
            return Err(IoError);
        }
        buf.copy_from_slice(&src[self.pos..end]);
        self.pos = end;
        Ok(())
    }
}

impl<R: Read + ?Sized> Read for &mut R {
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), IoError> {
        (**self).read_exact(buf)
    }
}

impl Read for &[u8] {
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), IoError> {
        if buf.len() > self.len() {
            return Err(IoError);
        }
        let (a, b) = self.split_at(buf.len());
        buf.copy_from_slice(a);
        *self = b;
        Ok(())
    }
}

impl Write for Cursor<Vec<u8>> {
    fn write_all(&mut self, buf: &[u8]) -> Result<(), IoError> {
        let end = self.pos + buf.len();
        if self.inner.len() < end {
            self.inner.resize(end, 0);
        }
        self.inner[self.pos..end].copy_from_slice(buf);
        self.pos = end;
        Ok(())
    }
}

impl Write for Vec<u8> {
    fn write_all(&mut self, buf: &[u8]) -> Result<(), IoError> {
        self.extend_from_slice(buf);
        Ok(())
    }
}

impl<W: Write + ?Sized> Write for &mut W {
    fn write_all(&mut self, buf: &[u8]) -> Result<(), IoError> {
        (**self).write_all(buf)
    }
}
