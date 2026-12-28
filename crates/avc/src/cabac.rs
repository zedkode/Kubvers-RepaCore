//! The arithmetic coder of H.264 (clause 9.3), decoder and encoder.

use crate::tables::{INIT, NEXT_LPS, RANGE_LPS};

/// Context states, packed as `pStateIdx * 2 + valMPS`.
#[derive(Clone)]
pub struct States(pub [u8; 460]);

impl States {
    /// `column` is 0 for I slices and 1 + cabac_init_idc otherwise.
    pub fn new(column: usize, qp: i32) -> Self {
        let mut s = [0; 460];
        for (s, init) in s.iter_mut().zip(&INIT) {
            let [m, n] = init[column].map(i32::from);
            let pre = (((m * qp.clamp(0, 51)) >> 4) + n).clamp(1, 126);
            *s = if pre <= 63 { (63 - pre) * 2 } else { (pre - 64) * 2 + 1 } as u8;
        }
        Self(s)
    }

    #[inline]
    fn lps(&self, ctx: usize, range: u32) -> u32 {
        u32::from(RANGE_LPS[(self.0[ctx] >> 1) as usize][(range >> 6 & 3) as usize])
    }

    #[inline]
    fn next(&mut self, ctx: usize, bit: bool) {
        let s = self.0[ctx];
        let (state, mps) = (s >> 1, s & 1 == 1);
        self.0[ctx] = if bit == mps {
            if state < 62 { s + 2 } else { s }
        } else {
            NEXT_LPS[state as usize] << 1 | u8::from(mps ^ (state == 0))
        };
    }
}

pub struct Decoder<'a> {
    pub st: States,
    data: &'a [u8],
    pos: usize,
    range: u32,
    value: u64,
    /// Bits of `value` below the 9-bit window.
    bits: i32,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8], st: States) -> Self {
        let mut d = Self { st, data, pos: 0, range: 510, value: 0, bits: -9 };
        d.refill();
        d
    }

    #[inline]
    fn refill(&mut self) {
        while self.bits <= 40 {
            self.value = self.value << 8 | u64::from(self.data.get(self.pos).copied().unwrap_or(0));
            self.pos += 1;
            self.bits += 8;
        }
    }

    /// True once more bits were used than the slice holds.
    pub fn overrun(&self) -> bool {
        self.pos as i64 * 8 - i64::from(self.bits) > self.data.len() as i64 * 8 + 16
    }

    #[inline]
    fn renorm(&mut self) {
        let s = self.range.leading_zeros() as i32 - 23;
        self.range <<= s;
        self.bits -= s;
        if self.bits < 0 {
            self.refill();
        }
    }

    #[inline]
    pub fn bin(&mut self, ctx: usize) -> bool {
        let lps = self.st.lps(ctx, self.range);
        self.range -= lps;
        let scaled = u64::from(self.range) << self.bits;
        let mut bit = self.st.0[ctx] & 1 == 1;
        if self.value >= scaled {
            self.value -= scaled;
            self.range = lps;
            bit = !bit;
        }
        self.st.next(ctx, bit);
        self.renorm();
        bit
    }

    #[inline]
    pub fn bypass(&mut self) -> bool {
        if self.bits == 0 {
            self.refill();
        }
        self.bits -= 1;
        let scaled = u64::from(self.range) << self.bits;
        let bit = self.value >= scaled;
        if bit {
            self.value -= scaled;
        }
        bit
    }

    pub fn terminate(&mut self) -> bool {
        self.range -= 2;
        let end = self.value >= u64::from(self.range) << self.bits;
        if !end {
            self.renorm();
        }
        end
    }
}

pub struct Encoder {
    pub st: States,
    low: u32,
    range: u32,
    queue: i32,
    outstanding: usize,
    pub out: Vec<u8>,
}

impl Encoder {
    pub fn new(st: States) -> Self {
        // The first bit is always zero and is not written, hence -9.
        Self { st, low: 0, range: 510, queue: -9, outstanding: 0, out: Vec::new() }
    }

    #[inline]
    fn put(&mut self) {
        if self.queue < 0 {
            return;
        }
        let v = self.low >> (self.queue + 10);
        self.low &= (0x400 << self.queue) - 1;
        self.queue -= 8;
        if v & 0xff == 0xff {
            self.outstanding += 1;
            return;
        }
        let carry = (v >> 8) as u8;
        if carry > 0
            && let Some(last) = self.out.last_mut()
        {
            *last = last.wrapping_add(1);
        }
        self.out.resize(self.out.len() + self.outstanding, carry.wrapping_sub(1));
        self.outstanding = 0;
        self.out.push(v as u8);
    }

    #[inline]
    fn renorm(&mut self) {
        let s = self.range.leading_zeros() as i32 - 23;
        self.range <<= s;
        self.low <<= s;
        self.queue += s;
        self.put();
    }

    #[inline]
    pub fn bin(&mut self, ctx: usize, bit: bool) {
        let lps = self.st.lps(ctx, self.range);
        self.range -= lps;
        if bit != (self.st.0[ctx] & 1 == 1) {
            self.low += self.range;
            self.range = lps;
        }
        self.st.next(ctx, bit);
        self.renorm();
    }

    #[inline]
    pub fn bypass(&mut self, bit: bool) {
        self.low = self.low * 2 + if bit { self.range } else { 0 };
        self.queue += 1;
        self.put();
    }

    pub fn terminate(&mut self, end: bool) {
        self.range -= 2;
        if !end {
            return self.renorm();
        }
        // EncodeFlush; the last bit written is the RBSP stop bit, then zeros up to a whole byte.
        self.low = ((self.low + self.range) | 1) << 9;
        self.queue += 9;
        self.put();
        self.put();
        self.low <<= -self.queue;
        self.queue = 0;
        self.put();
        self.out.resize(self.out.len() + self.outstanding, 0xff);
        self.outstanding = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_and_decoder_agree() {
        for seed in 1..200u64 {
            let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut rnd = || {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x >> 20
            };
            let ops: Vec<(u64, usize, bool)> =
                (0..rnd() % 3000).map(|_| (rnd() % 8, (rnd() % 460) as usize, rnd() % 11 < 3)).collect();
            let st = States::new((seed % 4) as usize, (seed % 52) as i32);
            let mut e = Encoder::new(st.clone());
            for &(k, c, b) in &ops {
                match k {
                    0 => e.terminate(false),
                    1 | 2 => e.bypass(b),
                    _ => e.bin(c, b),
                }
            }
            e.terminate(true);
            let mut d = Decoder::new(&e.out, st);
            for &(k, c, b) in &ops {
                let got = match k {
                    0 => d.terminate(),
                    1 | 2 => d.bypass(),
                    _ => d.bin(c),
                };
                assert_eq!(got, b && k > 0);
            }
            assert!(d.terminate() && !d.overrun());
        }
    }
}
