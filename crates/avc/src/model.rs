//! Context mixing for CABAC bins.

use repacore_entropy::logistic::{Apm, FRESH, Mixer, T, p16};

pub const CONTEXTS: usize = 12;
const N: usize = CONTEXTS * 2 + 2;
/// Largest hash table: 2^24 pairs of counters, 128 MiB.
const MAX_BITS: u32 = 24;
const SETS: usize = 1088;
/// H.264 contexts, then two of our own for signs.
const KINDS: usize = 462;
pub const COEF_SIGN: usize = 460;
pub const MVD_SIGN: usize = 461;

/// Contexts of one bin: values to hash, and a mixer weight set below `SETS`.
#[derive(Default)]
pub struct Cx {
    pub c: [u64; CONTEXTS],
    pub sel: u32,
}

pub struct Model {
    /// One counter per CABAC context and state: the original coder's own estimate, calibrated.
    base: Vec<u32>,
    plain: Vec<u32>,
    /// A slow and a fast counter per hashed context.
    table: Vec<[u32; 2]>,
    hints: Vec<u32>,
    shift: u32,
    idx: [usize; CONTEXTS],
    own: usize,
    ctx: usize,
    x: [i32; N],
    by_ctx: Mixer<N>,
    by_sel: Mixer<N>,
    apm: Apm,
    fine: Apm,
}

/// Binary logarithm of the table size for `len` bytes of data.
fn bits(len: usize) -> u32 {
    len.saturating_mul(16).max(1).ilog2().clamp(12, MAX_BITS)
}

/// Bytes of memory that modelling `len` bytes takes.
pub fn memory(len: usize) -> u64 {
    8 << bits(len)
}

/// The hash table, in huge pages where the system has them: it is read at random, and address
/// translation in small pages costs about a fifth of the speed.
fn table(n: usize) -> Vec<[u32; 2]> {
    let mut t: Vec<[u32; 2]> = Vec::with_capacity(n);
    let skip = t.as_ptr().align_offset(4096);
    if skip < n {
        // SAFETY: the range starts on a page and ends within this allocation; the call is only advice.
        unsafe { libc::madvise(t.as_mut_ptr().add(skip).cast(), (n - skip) * 8, libc::MADV_HUGEPAGE) };
    }
    t.resize(n, [FRESH; 2]);
    t
}

impl Model {
    /// `len` is the size of the data to model; small data does not fill the largest table.
    pub fn new(len: usize) -> Self {
        let bits = bits(len);
        Self {
            base: vec![FRESH; KINDS * 128],
            plain: vec![FRESH; KINDS],
            table: table(1 << bits),
            hints: vec![FRESH; 1024],
            shift: 64 - bits,
            idx: [0; CONTEXTS],
            own: 0,
            ctx: 0,
            x: [0; N],
            by_ctx: Mixer::new(KINDS, 3),
            by_sel: Mixer::new(SETS, 3),
            apm: Apm::new(KINDS),
            fine: Apm::new(1 << 12),
        }
    }

    /// Probability of a one for the bin of CABAC context `ctx` in state `state`.
    #[inline]
    pub fn p(&mut self, ctx: usize, state: u8, cx: &Cx) -> u32 {
        let t = &*T;
        self.ctx = ctx;
        self.own = ctx << 7 | state as usize;
        let input = |c: u32| t.input(c);
        self.x[0] = input(self.base[self.own]);
        self.x[1] = input(self.plain[ctx]);
        for (j, &c) in cx.c.iter().enumerate() {
            let h = (c ^ (ctx as u64) << 50 ^ (j as u64) << 60).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let i = ((h ^ h >> 29).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> self.shift) as usize;
            self.idx[j] = i;
            let s = self.table[i];
            self.x[2 + 2 * j] = input(s[0]);
            self.x[3 + 2 * j] = input(s[1]);
        }
        let a = self.by_ctx.mix(&self.x, ctx);
        let b = self.by_sel.mix(&self.x, (cx.sel as usize).min(SETS - 1));
        let x = (a + b) >> 1;
        (t.squash(x) * 2 + self.apm.refine(x, ctx) + self.fine.refine(x, self.idx[1] & 4095)) >> 2
    }

    #[inline]
    pub fn update(&mut self, bit: bool) {
        let t = &*T;
        t.update(&mut self.base[self.own], bit, 1000);
        t.update(&mut self.plain[self.ctx], bit, 1000);
        for &i in &self.idx {
            let s = &mut self.table[i];
            t.update(&mut s[0], bit, 1000);
            t.update(&mut s[1], bit, 14);
        }
        self.by_ctx.update(bit, t);
        self.by_sel.update(bit, t);
        self.apm.update(bit, 6);
        self.fine.update(bit, 6);
    }

    #[inline]
    pub fn hint(&self, h: u32) -> u32 {
        if h == 0 { 32_768 } else { p16(self.hints[h as usize & 1023]) }
    }

    #[inline]
    pub fn update_hint(&mut self, h: u32, bit: bool) {
        if h > 0 {
            T.update(&mut self.hints[h as usize & 1023], bit, 1000);
        }
    }
}
