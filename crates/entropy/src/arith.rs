//! Carry-less binary arithmetic coder with 16-bit probabilities, and two simple adaptive byte models.

use crate::logistic::{FRESH, T, p16};

pub struct Encoder {
    lo: u32,
    hi: u32,
    pub out: Vec<u8>,
}

impl Default for Encoder {
    fn default() -> Self {
        Self { lo: 0, hi: u32::MAX, out: Vec::new() }
    }
}

#[inline]
fn split(lo: u32, hi: u32, p1: u32) -> u32 {
    lo + ((u64::from(hi - lo) * u64::from(p1.clamp(1, 65_535))) >> 16) as u32
}

impl Encoder {
    /// Codes `bit`, where `p1` is the 16-bit probability of a one.
    #[inline]
    pub fn encode(&mut self, bit: bool, p1: u32) {
        let mid = split(self.lo, self.hi, p1);
        if bit {
            self.hi = mid
        } else {
            self.lo = mid + 1
        }
        while (self.lo ^ self.hi) >> 24 == 0 {
            self.out.push((self.hi >> 24) as u8);
            self.lo <<= 8;
            self.hi = self.hi << 8 | 255;
        }
    }

    /// Writes the fewest bytes that still identify the final interval; the decoder reads zeros after.
    pub fn finish(mut self) -> Vec<u8> {
        for n in 0..=4u32 {
            let mask = u32::MAX.checked_shr(n * 8).unwrap_or(0);
            let v = if n == 4 { self.lo } else { self.lo.saturating_add(mask) & !mask };
            if v >= self.lo && v <= self.hi {
                self.out.extend_from_slice(&v.to_be_bytes()[..n as usize]);
                break;
            }
        }
        self.out
    }
}

pub struct Decoder<'a> {
    lo: u32,
    hi: u32,
    x: u32,
    data: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let mut d = Self { lo: 0, hi: u32::MAX, x: 0, data, pos: 0 };
        for _ in 0..4 {
            d.x = d.x << 8 | d.next();
        }
        d
    }

    #[inline]
    fn next(&mut self) -> u32 {
        let b = self.data.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        u32::from(b)
    }

    /// True once clearly more bytes were consumed than exist, i.e. the stream is damaged.
    pub fn exhausted(&self) -> bool {
        self.pos > self.data.len() + 8
    }

    #[inline]
    pub fn decode(&mut self, p1: u32) -> bool {
        let mid = split(self.lo, self.hi, p1);
        let bit = self.x <= mid;
        if bit {
            self.hi = mid
        } else {
            self.lo = mid + 1
        }
        while (self.lo ^ self.hi) >> 24 == 0 {
            self.lo <<= 8;
            self.hi = self.hi << 8 | 255;
            self.x = self.x << 8 | self.next();
        }
        bit
    }
}

struct Order {
    t: Vec<u32>,
    order1: bool,
    prev: usize,
}

impl Order {
    fn new(order1: bool) -> Self {
        Self { t: vec![FRESH; if order1 { 1 << 16 } else { 256 }], order1, prev: 0 }
    }

    fn byte(&mut self, mut code: impl FnMut(u32, u32) -> bool) -> u8 {
        let base = if self.order1 { self.prev << 8 } else { 0 };
        let mut c = 1usize;
        for i in (0..8).rev() {
            let slot = &mut self.t[base | c];
            let bit = code(p16(*slot), i);
            T.update(slot, bit, 250);
            c = c << 1 | usize::from(bit);
        }
        self.prev = c & 255;
        c as u8
    }
}

pub fn encode_bytes(d: &[u8], order1: bool) -> Vec<u8> {
    let (mut m, mut e) = (Order::new(order1), Encoder::default());
    for &b in d {
        m.byte(|p, i| {
            let bit = b >> i & 1 == 1;
            e.encode(bit, p);
            bit
        });
    }
    e.finish()
}

pub fn decode_bytes(data: &[u8], n: usize, order1: bool) -> Vec<u8> {
    let (mut m, mut d) = (Order::new(order1), Decoder::new(data));
    let mut out = Vec::with_capacity(n.min(1 << 24));
    while out.len() < n && !d.exhausted() {
        out.push(m.byte(|p, _| d.decode(p)));
    }
    out
}
