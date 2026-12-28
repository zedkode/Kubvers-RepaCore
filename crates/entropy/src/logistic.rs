//! Integer logistic mixing shared by all context-mixing models. No floating point is used, so
//! every platform computes the same probabilities, which decoding depends on.

use std::sync::LazyLock;

/// Log-odds are fixed point with 8 fractional bits, limited to +-2047.
pub struct Tables {
    squash: [u16; 4096],
    stretch: [i16; 4096],
    rate: [u32; 1024],
    trust: [i32; 1024],
}

pub static T: LazyLock<Tables> = LazyLock::new(|| {
    // e^(-1/256) in 0.62 fixed point, multiplied up step by step.
    const STEP: u128 = 4593706758521714574;
    let mut squash = [0u16; 4096];
    let mut e = 1u128 << 62;
    for k in 0..2048usize {
        let p = ((1u128 << 78) / ((1u128 << 62) + e)) as u32;
        squash[2048 + k] = p.min(65_535 - 16) as u16;
        if k > 0 {
            squash[2048 - k] = (65_536 - p).max(16) as u16;
        }
        e = (e * STEP) >> 62;
    }
    squash[0] = squash[1];
    let mut stretch = [0i16; 4096];
    let mut d = 0;
    for (i, s) in stretch.iter_mut().enumerate() {
        while d < 4095 && u32::from(squash[d]) < i as u32 * 16 + 8 {
            d += 1;
        }
        *s = d as i16 - 2048;
    }
    let mut rate = [0u32; 1024];
    for (n, r) in rate.iter_mut().enumerate() {
        *r = 655_360 / (n as u32 * 10 + 16);
    }
    let mut trust = [0i32; 1024];
    for (n, t) in trust.iter_mut().enumerate() {
        *t = (65_536 * (n * 4 + 1) / (n * 4 + 6)) as i32;
    }
    Tables { squash, stretch, rate, trust }
});

impl Tables {
    /// Log-odds to a 16-bit probability.
    #[inline]
    pub fn squash(&self, x: i32) -> u32 {
        u32::from(self.squash[(x.clamp(-2047, 2047) + 2048) as usize])
    }

    #[inline]
    pub fn stretch(&self, p16: u32) -> i32 {
        i32::from(self.stretch[(p16 >> 4) as usize & 4095])
    }

    /// Log-odds of a counter, scaled down while it has seen little.
    #[inline]
    pub fn input(&self, c: u32) -> i32 {
        (self.stretch(p16(c)) * self.trust[(c & 1023) as usize]) >> 16
    }

    /// Moves a counter (22-bit probability of a one, 10-bit count) towards `bit`.
    #[inline]
    pub fn update(&self, c: &mut u32, bit: bool, limit: u32) {
        let n = *c & 1023;
        let p = *c >> 10;
        let target = if bit { (1 << 22) - 1 } else { 0i64 };
        let np = i64::from(p) + (((target - i64::from(p)) * i64::from(self.rate[n as usize])) >> 16);
        *c = (np as u32) << 10 | (n + u32::from(n < limit));
    }
}

/// A fresh counter: probability one half, nothing seen.
pub const FRESH: u32 = 1 << 31;

#[inline]
pub fn p16(c: u32) -> u32 {
    c >> 16
}

const LIMIT: i32 = (1 << 19) - 1;

/// Online logistic regression over `N` inputs with selectable weight sets.
pub struct Mixer<const N: usize> {
    w: Vec<[i32; N]>,
    x: [i32; N],
    sel: usize,
    pub out: i32,
    rate: i32,
}

impl<const N: usize> Mixer<N> {
    pub fn new(sets: usize, rate: i32) -> Self {
        Self { w: vec![[(65_536 * 5 / 4) / N as i32; N]; sets], x: [0; N], sel: 0, out: 0, rate }
    }

    #[inline]
    pub fn mix(&mut self, x: &[i32; N], sel: usize) -> i32 {
        self.x = *x;
        self.sel = sel;
        // Weights stay below 2^19 and inputs below 2^11, so products fit in 32 bits.
        let s: i32 = self.w[sel].iter().zip(x).map(|(&w, &x)| (w * x) >> 8).sum();
        self.out = (s >> 8).clamp(-2047, 2047);
        self.out
    }

    #[inline]
    pub fn update(&mut self, bit: bool, t: &Tables) {
        let err = (if bit { 65_535 } else { 0 }) - t.squash(self.out) as i32;
        for (w, &x) in self.w[self.sel].iter_mut().zip(&self.x) {
            *w = (*w + ((x * err * self.rate) >> 18)).clamp(-LIMIT, LIMIT);
        }
    }
}

/// Secondary estimation: refines a probability given a small context.
pub struct Apm {
    t: Vec<u16>,
    idx: usize,
}

impl Apm {
    pub fn new(contexts: usize) -> Self {
        let t = (0..contexts * 33).map(|i| T.squash((i as i32 % 33 - 16) * 128) as u16).collect();
        Self { t, idx: 0 }
    }

    #[inline]
    pub fn refine(&mut self, x: i32, cx: usize) -> u32 {
        let pos = (x.clamp(-2047, 2047) + 2048) as usize;
        let (lo, w) = (pos >> 7, (pos & 127) as u32);
        let at = cx * 33 + lo;
        self.idx = at + usize::from(w > 63);
        (u32::from(self.t[at]) * (128 - w) + u32::from(self.t[at + 1]) * w) >> 7
    }

    #[inline]
    pub fn update(&mut self, bit: bool, shift: u32) {
        let v = i32::from(self.t[self.idx]);
        let target = if bit { 65_535 } else { 0 };
        self.t[self.idx] = (v + ((target - v) >> shift)) as u16;
    }
}
