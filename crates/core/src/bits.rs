//! MSB-first bit packing.

use crate::{Error, Result};

/// Bits needed to tell `n` different values apart (0 when there is only one).
pub fn width(n: u64) -> u32 {
    if n <= 1 { 0 } else { 64 - (n - 1).leading_zeros() }
}

#[derive(Default)]
pub struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitWriter {
    pub fn put(&mut self, v: u64, bits: u32) {
        debug_assert!(bits <= 32 && (v >> bits) == 0);
        self.acc = self.acc << bits | v;
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
    }

    pub fn bit_len(&self) -> u64 {
        self.out.len() as u64 * 8 + u64::from(self.n)
    }

    /// Pads with zero bits to a byte boundary.
    pub fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }

    /// Whole bytes written so far, leaving a partial byte pending.
    pub fn drain(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

pub struct BitReader<'a> {
    buf: &'a [u8],
    pos: u64,
}

impl<'a> BitReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn get(&mut self, bits: u32) -> Result<u64> {
        debug_assert!(bits <= 32);
        if self.pos.saturating_add(u64::from(bits)) > self.buf.len() as u64 * 8 {
            return Err(Error::Truncated("bit stream".into()));
        }
        let (first, skip) = ((self.pos / 8) as usize, (self.pos % 8) as u32);
        let mut acc = 0u64;
        let need = (skip + bits).div_ceil(8) as usize;
        for &b in &self.buf[first..first + need] {
            acc = acc << 8 | u64::from(b);
        }
        self.pos += u64::from(bits);
        let drop = need as u32 * 8 - skip - bits;
        Ok(acc >> drop & ((1u64 << bits) - 1))
    }

    /// The next bits without consuming them; bits past the end read as zero.
    pub fn peek(&mut self, bits: u32) -> u64 {
        let pos = self.pos;
        let v = self.get(bits).unwrap_or(0);
        self.pos = pos;
        v
    }

    pub fn bit(&mut self) -> Result<bool> {
        Ok(self.get(1)? == 1)
    }

    pub fn align(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }

    pub fn skip(&mut self, bits: u64) {
        self.pos = self.pos.saturating_add(bits);
    }

    pub fn bit_pos(&self) -> u64 {
        self.pos
    }
}
