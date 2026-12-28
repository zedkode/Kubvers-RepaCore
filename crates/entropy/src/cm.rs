//! General context-mixing byte coder: orders 1 to 6, a word context and a match model predict each
//! bit; a mixer weighs them and an APM corrects the result.

use crate::arith::{Decoder, Encoder};
use crate::logistic::{Apm, FRESH, Mixer, T, p16};

const N: usize = 9;
const HASHED: usize = 6;

struct Model {
    order0: Vec<u32>,
    order1: Vec<u32>,
    /// Hashed bitwise contexts: tag in the first slot of 16, counters for one nibble in the rest.
    table: Vec<[u32; 16]>,
    mask: usize,
    base: [usize; HASHED],
    ctx: [u32; HASHED],
    word: u32,
    history: Vec<u8>,
    heads: Vec<u32>,
    hmask: usize,
    ptr: usize,
    len: usize,
    confidence: [u32; 64],
    mixer: Mixer<N>,
    fine: Mixer<N>,
    apm: [Apm; 2],
    x: [i32; N],
    expected: Option<bool>,
    c0: usize,
    c4: u64,
    p: u32,
}

fn mix_hash(a: u64, salt: u64) -> u32 {
    ((a.wrapping_add(salt)).wrapping_mul(0x9e37_79b9_7f4a_7c15 ^ salt << 32) >> 32) as u32
}

impl Model {
    fn new(len: usize) -> Self {
        // Table sizes follow the input so small buffers stay cheap; both sides know the length.
        let slots = (len * 2).next_power_of_two().clamp(1 << 10, 1 << 20);
        let heads = len.next_power_of_two().clamp(1 << 8, 1 << 20);
        let mut m = Self {
            order0: vec![FRESH; 256],
            order1: vec![FRESH; 1 << 16],
            table: vec![[FRESH; 16]; slots],
            mask: slots - 1,
            base: [0; HASHED],
            ctx: [0; HASHED],
            word: 0,
            history: Vec::with_capacity(len.min(1 << 26)),
            heads: vec![0; heads],
            hmask: heads - 1,
            ptr: 0,
            len: 0,
            confidence: [FRESH; 64],
            mixer: Mixer::new(256, 6),
            fine: Mixer::new(2048, 6),
            apm: [Apm::new(256), Apm::new(1 << 16)],
            x: [0; N],
            expected: None,
            c0: 1,
            c4: 0,
            p: 32_768,
        };
        m.byte_contexts();
        m.predict();
        m
    }

    fn byte_contexts(&mut self) {
        let c = self.c4;
        let ctx = [
            c & 0xffff,
            c & 0xff_ffff,
            c & 0xffff_ffff,
            c & 0xff_ffff_ffff,
            c & 0xffff_ffff_ffff,
            u64::from(self.word) | (c & 0xff) << 32,
        ];
        for (i, c) in ctx.into_iter().enumerate() {
            self.ctx[i] = mix_hash(c, i as u64 + 1);
        }
        self.nibble();
    }

    /// Finds the 16-counter slot of every hashed context for the next nibble.
    fn nibble(&mut self) {
        for i in 0..HASHED {
            let h = if self.c0 == 1 { self.ctx[i] } else { mix_hash(u64::from(self.ctx[i]), self.c0 as u64 + 100) };
            let tag = h >> 12 | 1;
            let first = (h as usize ^ (i << 17)) & self.mask;
            let second = first ^ 1;
            let quality = |s: &[u32; 16]| s[1] & 1023;
            let at = if self.table[first][0] == tag {
                first
            } else if self.table[second][0] == tag {
                second
            } else {
                let a = if quality(&self.table[first]) <= quality(&self.table[second]) { first } else { second };
                self.table[a] = [FRESH; 16];
                self.table[a][0] = tag;
                a
            };
            self.base[i] = at;
        }
    }

    fn predict(&mut self) {
        let t = &*T;
        let k = self.slot();
        let input = |c: u32| t.input(c);
        self.x[0] = input(self.order0[self.c0]);
        self.x[1] = input(self.order1[(self.c4 as usize & 255) << 8 | self.c0]);
        for i in 0..HASHED {
            self.x[2 + i] = input(self.table[self.base[i]][k]);
        }
        self.expected = None;
        self.x[8] = 0;
        if self.len > 0 {
            let bits = usize::BITS - 1 - self.c0.leading_zeros();
            let b = usize::from(self.history[self.ptr]) | 256;
            if b >> (8 - bits) == self.c0 {
                let bit = b >> (7 - bits) & 1 == 1;
                self.expected = Some(bit);
                let s = t.stretch(p16(self.confidence[self.len.min(63)]));
                self.x[8] = if bit { s } else { -s };
            }
        }
        let length_class = if self.expected.is_none() { 0 } else { self.len.ilog2() as usize + 1 };
        let a = self.mixer.mix(&self.x, self.c0);
        let b = self.fine.mix(&self.x, length_class.min(7) << 8 | self.c4 as usize & 255);
        let x = (a + b) >> 1;
        let p = t.squash(x);
        let q = self.apm[0].refine(x, self.c0);
        let r = self.apm[1].refine(x, (self.c4 as usize & 255) << 8 | self.c0);
        self.p = (2 * p + q + r) >> 2;
    }

    fn slot(&self) -> usize {
        // Position inside the 16-entry slot: 1..15 for the bits of the current nibble.
        let bits = usize::BITS - 1 - self.c0.leading_zeros();
        let inside = bits % 4;
        1 << inside | self.c0 & ((1 << inside) - 1)
    }

    fn update(&mut self, bit: bool) {
        let t = &*T;
        let k = self.slot();
        t.update(&mut self.order0[self.c0], bit, 250);
        t.update(&mut self.order1[(self.c4 as usize & 255) << 8 | self.c0], bit, 250);
        for i in 0..HASHED {
            t.update(&mut self.table[self.base[i]][k], bit, 120);
        }
        if let Some(e) = self.expected {
            t.update(&mut self.confidence[self.len.min(63)], e == bit, 1000);
            if e != bit {
                self.len = 0;
            }
        }
        self.mixer.update(bit, t);
        self.fine.update(bit, t);
        self.apm[0].update(bit, 6);
        self.apm[1].update(bit, 6);
        self.c0 = self.c0 << 1 | usize::from(bit);
        if self.c0 >= 256 {
            self.byte_done();
        } else if self.c0 >= 16 && self.c0 < 32 {
            self.nibble();
        }
        self.predict();
    }

    fn byte_done(&mut self) {
        let b = self.c0 as u8;
        self.c0 = 1;
        self.c4 = self.c4 << 8 | u64::from(b);
        self.history.push(b);
        self.word = if b.is_ascii_alphanumeric() || b >= 128 {
            (self.word ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(0x2f0b_4c47)
        } else {
            0
        };
        let n = self.history.len();
        if self.len > 0 {
            self.ptr += 1;
            self.len += 1;
        }
        if n >= 6 {
            let h = mix_hash(self.c4 & 0xffff_ffff_ffff, 77) as usize & self.hmask;
            if self.len == 0 {
                self.ptr = self.heads[h] as usize;
                if self.ptr > 0 {
                    while self.len < 400
                        && self.len < self.ptr
                        && self.history[n - 1 - self.len] == self.history[self.ptr - 1 - self.len]
                    {
                        self.len += 1;
                    }
                }
            }
            self.heads[h] = n as u32;
        }
        self.byte_contexts();
    }
}

pub fn encode(d: &[u8]) -> Vec<u8> {
    let (mut m, mut e) = (Model::new(d.len()), Encoder::default());
    for &b in d {
        for i in (0..8).rev() {
            let bit = b >> i & 1 == 1;
            e.encode(bit, m.p);
            m.update(bit);
        }
    }
    e.finish()
}

/// Stops early when the stream is clearly damaged; the caller checks the length.
pub fn decode(data: &[u8], n: usize) -> Vec<u8> {
    let (mut m, mut d) = (Model::new(n), Decoder::new(data));
    while m.history.len() < n && !d.exhausted() {
        let bit = d.decode(m.p);
        m.update(bit);
    }
    m.history
}
