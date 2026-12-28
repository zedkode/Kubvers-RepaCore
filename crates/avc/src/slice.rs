//! Slice data syntax (H.264 clauses 7.3.4, 7.3.5 and 9.3.3.1). One parser serves both directions:
//! whatever supplies the bins, the parser derives the same contexts from what it has seen so far.

use crate::headers::{Header, SliceKind};
use crate::model::{COEF_SIGN, CONTEXTS, Cx, MVD_SIGN};
use repacore_core::{Result, corrupt};

pub trait Bins {
    /// False when modelling contexts are not used and need not be computed.
    const MODEL: bool;
    fn bin(&mut self, ctx: usize, cx: &Cx) -> bool;
    /// `hint` is a small context; 0 means nothing is known about the bin.
    fn bypass(&mut self, hint: u32) -> bool;
    /// A sign: uncompressed in H.264, modelled here. `id` is `COEF_SIGN` or `MVD_SIGN`.
    fn sign(&mut self, id: usize, cx: &Cx) -> bool;
    fn terminate(&mut self) -> bool;
    fn overrun(&self) -> bool;
}

const SKIP: u8 = 1;
const DIRECT: u8 = 2;
const INTER: u8 = 3;
const I4: u8 = 4;
const I8: u8 = 5;
const I16: u8 = 6;

/// Coefficients kept per macroblock: 16 luma and 8 chroma blocks of 16.
const COEFS: usize = 24 * 16;

#[derive(Clone, Copy, Default)]
struct Mb {
    slice: u32,
    kind: u8,
    /// Luma in bits 0 to 3, chroma (0 to 2) from bit 4.
    cbp: u8,
    t8: bool,
    chroma_mode: u8,
    /// Coded DC blocks: luma, Cb, Cr.
    dc: u8,
    /// Coded 4x4 blocks in raster order: 16 luma, 4 Cb, 4 Cr.
    nz: u32,
    /// Per list, 8x8 blocks with a reference index above zero.
    refs: [u8; 2],
    mvd: [[[u8; 2]; 16]; 2],
    /// Signs of the motion differences: two bits per component, bit 0 for nonzero.
    mvd_sign: [[u8; 16]; 2],
    /// Intra prediction modes per 4x4 block, plus one; 0 where there is none.
    modes: [u8; 16],
    /// Nonzero coefficients per block.
    count: [u8; 24],
    qp: i8,
}

#[derive(Clone)]
struct Frame {
    mb: Vec<Mb>,
    /// Coefficients clamped to one byte.
    coef: Vec<i8>,
    /// Quantiser the last slice of the picture started with.
    qp: i32,
}

impl Frame {
    fn new(mbs: usize) -> Self {
        Self { mb: vec![Mb::default(); mbs], coef: vec![0; mbs * COEFS], qp: 26 }
    }
}

/// Bytes of memory for the pictures of a stream with this many macroblocks per picture.
pub fn memory(mbs: usize) -> u64 {
    4 * mbs as u64 * (size_of::<Mb>() + COEFS) as u64
}

/// The picture being parsed and the previous picture of each slice type. All have one size.
#[derive(Clone, Default)]
pub struct Pictures {
    cur: Option<Frame>,
    prev: [Option<Frame>; 3],
    kind: usize,
    slice: u32,
}

/// 4x4 blocks in coding order to raster order.
const RASTER: [usize; 16] = [0, 1, 4, 5, 2, 3, 6, 7, 8, 9, 12, 13, 10, 11, 14, 15];
/// Zigzag scan of a 4x4 block, raster positions.
const ZIGZAG4: [u8; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
const ZIGZAG8: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];
const SIG8: [u8; 63] = [
    0, 1, 2, 3, 4, 5, 5, 4, 4, 3, 3, 4, 4, 4, 5, 5, 4, 4, 4, 4, 3, 3, 6, 7, 7, 7, 8, 9, 10, 9, 8, 7, 7, 6, 11, 12, 13,
    11, 6, 7, 8, 9, 14, 10, 9, 8, 6, 11, 12, 13, 11, 6, 9, 14, 10, 9, 11, 12, 13, 11, 14, 10, 12,
];
const LAST8: [u8; 63] = [
    0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3,
    3, 3, 4, 4, 4, 4, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8,
];

/// Block categories (ctxBlockCat) and their context offsets.
const LUMA_DC: usize = 0;
const LUMA_AC: usize = 1;
const LUMA4: usize = 2;
const CHROMA_DC: usize = 3;
const CHROMA_AC: usize = 4;
const LUMA8: usize = 5;
/// Coefficients whose signs are modelled.
const LOW: usize = 6;
const LEN: [usize; 6] = [16, 15, 16, 4, 15, 64];
const CBF: [usize; 5] = [85, 89, 93, 97, 101];
const SIG: [usize; 6] = [105, 120, 134, 149, 152, 402];
const LAST: [usize; 6] = [166, 181, 195, 210, 213, 417];
const ABS: [usize; 6] = [227, 237, 247, 257, 266, 426];

/// Position of coefficient `i` of a block inside the macroblock's coefficient store.
#[inline]
fn place(cat: usize, block: usize, i: usize) -> usize {
    match cat {
        LUMA_DC => ZIGZAG4[i] as usize * 16,
        LUMA_AC | CHROMA_AC => block * 16 + i + 1,
        LUMA4 => block * 16 + i,
        CHROMA_DC => (block + i) * 16,
        // An 8x8 block is spread over its four 4x4 blocks so that frequencies line up.
        _ => (block + (i & 1) + (i >> 1 & 1) * 4) * 16 + (i >> 2),
    }
}

/// Logarithmic quantisation to 0..=11.
#[inline]
fn q(v: u32) -> u32 {
    match v {
        0..=4 => v,
        5..=6 => 5,
        7..=9 => 6,
        10..=14 => 7,
        15..=22 => 8,
        23..=40 => 9,
        41..=80 => 10,
        _ => 11,
    }
}

/// Packs up to ten small numbers into one context value, 6 bits each.
macro_rules! cx {
    ($($v:expr),+) => {{ let mut h = 0u64; $(h = h << 6 | u64::from((($v) as u32).min(63));)+ h }};
}

/// A difference as a number from 0 to 24.
#[inline]
fn near(a: i32, b: i32) -> u32 {
    (a - b + 12).clamp(0, 24) as u32
}

struct Parser<'a, B> {
    b: &'a mut B,
    h: &'a Header,
    cur: &'a mut Frame,
    prev: Option<&'a Frame>,
    slice: u32,
    addr: usize,
    left: Option<usize>,
    top: Option<usize>,
    qp: i32,
    dqp: bool,
}

/// Parses all macroblocks of a slice. On error the state is unspecified and must be discarded.
pub fn parse<B: Bins>(pics: &mut Pictures, h: &Header, b: &mut B) -> Result<()> {
    if pics.cur.as_ref().is_some_and(|f| f.mb.len() != h.mbs) {
        return corrupt("the picture size changes");
    }
    if pics.cur.is_none() {
        pics.cur = Some(Frame::new(h.mbs));
    } else if h.first_mb == 0 {
        let old = pics.prev[pics.kind].take();
        pics.prev[pics.kind] = pics.cur.take();
        pics.cur = Some(old.unwrap_or_else(|| Frame::new(h.mbs)));
    }
    pics.kind = h.kind as usize;
    pics.slice += 1;
    let Some(cur) = pics.cur.as_mut() else { return corrupt("no picture") };
    cur.qp = h.qp;
    let prev = pics.prev[h.kind as usize].as_ref();
    let mut p =
        Parser { b, h, cur, prev, slice: pics.slice, addr: h.first_mb, left: None, top: None, qp: h.qp, dqp: false };
    loop {
        p.macroblock()?;
        if p.b.terminate() {
            return Ok(());
        }
        p.addr += 1;
        if p.addr >= h.mbs || p.b.overrun() {
            return corrupt("slice runs past the picture");
        }
    }
}

impl<B: Bins> Parser<'_, B> {
    fn near(&self, n: Option<usize>) -> Mb {
        n.map_or_else(Mb::default, |i| self.cur.mb[i])
    }

    /// Contexts for syntax elements outside residuals: `v` from most to least important.
    fn plain(&self, tag: u32, v: [u32; 8]) -> Cx {
        if !B::MODEL {
            return Cx::default();
        }
        let [a, b, c, d, e, f, g, h] = v;
        Cx {
            c: [
                cx!(tag, a, b),
                cx!(tag, a, b, c),
                cx!(tag, a, b, c, d),
                cx!(tag, a, c),
                cx!(tag, a, d, 1),
                cx!(tag, a, e, 2),
                cx!(tag, a, b, e, 3),
                cx!(tag, a, b, c, d, e, f),
                cx!(tag, a, f, g),
                cx!(tag, a, b, f, 4),
                cx!(tag, a, g, h),
                cx!(tag, a, b, c, g, h),
            ],
            sel: 1024 + a.min(63),
        }
    }

    fn macroblock(&mut self) -> Result<()> {
        let (x, w) = (self.addr % self.h.mb_width, self.h.mb_width);
        let same = |i: usize| self.cur.mb[i].slice == self.slice;
        self.left = (x > 0).then(|| self.addr - 1).filter(|&i| i >= self.h.first_mb && same(i));
        self.top = self.addr.checked_sub(w).filter(|&i| i >= self.h.first_mb && same(i));
        self.cur.coef[self.addr * COEFS..][..COEFS].fill(0);
        let (a, t) = (self.near(self.left), self.near(self.top));
        let before = self.prev.map_or_else(Mb::default, |f| f.mb[self.addr]);
        let mut m = Mb { slice: self.slice, qp: self.qp as i8, ..Mb::default() };
        let around = if B::MODEL { self.around(&a, &t, &before) } else { [0; 6] };

        let inter = self.h.kind != SliceKind::I;
        let is_b = self.h.kind == SliceKind::B;
        let mut parts = Motion::default();
        if inter {
            let inc =
                usize::from(self.left.is_some() && a.kind != SKIP) + usize::from(self.top.is_some() && t.kind != SKIP);
            let [near, corner, then, soon, mass, busy] = around;
            let c = self.plain(1, [inc as u32, near, then, soon, corner, mass, busy, 0]);
            if self.b.bin(if is_b { 24 } else { 11 } + inc, &c) {
                m.kind = SKIP;
                self.dqp = false;
                self.cur.mb[self.addr] = m;
                return Ok(());
            }
            if !is_b {
                self.type_p(&mut m, &mut parts, &around);
            } else {
                self.type_b(&mut m, &mut parts, &a, &t, &around);
            }
        }
        if !inter || m.kind == 0 {
            self.type_i(&mut m, inter, &a, &t, &around)?;
        }

        let intra = m.kind >= I4;
        if intra {
            if m.kind == I4 && self.h.transform_8x8 && self.transform_flag(&m, &a, &t, &before) {
                m.kind = I8;
                m.t8 = true;
            }
            if m.kind != I16 {
                for i in 0..if m.t8 { 4 } else { 16 } {
                    self.intra_mode(&mut m, &a, &t, &before, i);
                }
            }
            self.chroma_mode(&mut m, &a, &t);
        } else if m.kind == INTER {
            self.motion(&mut m, &parts, &a, &t)?;
        }
        if m.kind != I16 {
            self.coded_blocks(&mut m, &a, &t, &before);
            if !intra
                && m.cbp & 15 != 0
                && self.h.transform_8x8
                && parts.whole_8x8
                && (m.kind != DIRECT || self.h.direct_8x8)
            {
                m.t8 = self.transform_flag(&m, &a, &t, &before);
            }
        }
        if m.cbp != 0 || m.kind == I16 {
            self.delta_qp(&mut m, &t, &before)?;
            self.cur.mb[self.addr] = m;
            self.residual(&mut m)?;
        } else {
            self.dqp = false;
        }
        self.cur.mb[self.addr] = m;
        Ok(())
    }

    /// What surrounds the macroblock here and in the previous picture: kinds of left and top, of
    /// the top corners, of the same place before, of its right and lower neighbour, and amounts.
    fn around(&self, a: &Mb, t: &Mb, before: &Mb) -> [u32; 6] {
        let w = self.h.mb_width;
        let x = self.addr % w;
        let kind =
            |i: Option<usize>| i.map(|i| &self.cur.mb[i]).filter(|m| m.slice == self.slice).map_or(0, |m| m.kind);
        let then = |i: usize| self.prev.and_then(|f| f.mb.get(i)).map_or(0, |m| m.kind);
        let mass = |m: &Mb| q(m.count.iter().map(|&c| u32::from(c)).sum());
        let corner = kind(self.addr.checked_sub(w + 1).filter(|_| x > 0)) * 8
            + kind(self.addr.checked_sub(w - 1).filter(|_| x + 1 < w));
        [
            (a.kind * 8 + t.kind).into(),
            corner.into(),
            before.kind.into(),
            (then(self.addr + 1) * 8 + then(self.addr + w)).into(),
            mass(before),
            mass(a) * 5 / 2 + mass(t) * 5 / 2,
        ]
    }

    fn type_i(&mut self, m: &mut Mb, inter: bool, a: &Mb, t: &Mb, around: &[u32; 6]) -> Result<()> {
        let base = match (inter, self.h.kind) {
            (false, _) => 3,
            (_, SliceKind::B) => 32,
            _ => 17,
        };
        let [near, corner, then, soon, mass, busy] = *around;
        let c = |s: &Self, bin: u32| {
            s.plain(
                2,
                [
                    bin + 8 * u32::from(inter),
                    near,
                    then,
                    corner,
                    (a.cbp >> 4 | t.cbp >> 4 << 2).into(),
                    mass,
                    busy,
                    soon,
                ],
            )
        };
        let first = if inter { 0 } else { usize::from(a.kind == I16) + usize::from(t.kind == I16) };
        let k = c(self, 0);
        if !self.b.bin(base + first, &k) {
            m.kind = I4;
            return Ok(());
        }
        if self.b.terminate() {
            return Err(repacore_core::Error::Unsupported("PCM macroblock".into()));
        }
        m.kind = I16;
        let (rest, wide) = if inter { (base, 0) } else { (base + 2, 1) };
        let k = c(self, 1);
        if self.b.bin(rest + 1, &k) {
            m.cbp = 15;
        }
        let k = c(self, 2);
        if self.b.bin(rest + 2, &k) {
            let k = c(self, 3);
            m.cbp |= 16 << u8::from(self.b.bin(rest + 2 + wide, &k));
        }
        let k = c(self, 4);
        let high = self.b.bin(rest + 3 + wide, &k);
        let k = c(self, 5 + u32::from(high));
        self.b.bin(rest + 3 + 2 * wide, &k);
        Ok(())
    }

    /// Leaves `kind` at 0 for an intra macroblock.
    fn type_p(&mut self, m: &mut Mb, p: &mut Motion, around: &[u32; 6]) {
        let [near, corner, then, soon, mass, busy] = *around;
        let c = |s: &Self, bin: u32| s.plain(3, [bin, near, then, corner, mass, busy, soon, s.qp as u32]);
        let k = c(self, 0);
        if self.b.bin(14, &k) {
            return;
        }
        m.kind = INTER;
        let k = c(self, 1);
        let shape = if self.b.bin(15, &k) {
            let k = c(self, 2);
            2 - usize::from(self.b.bin(17, &k))
        } else {
            let k = c(self, 3);
            3 * usize::from(self.b.bin(16, &k))
        };
        p.shape = shape;
        p.whole_8x8 = true;
        p.uses = [15, 0];
        if shape == 3 {
            for i in 0..4 {
                let c =
                    |s: &Self, bin: u32, i: usize| s.plain(4, [bin, i as u32, near, then, busy, mass, s.qp as u32, 0]);
                let k = c(self, 0, i);
                p.sub[i] = if self.b.bin(21, &k) {
                    0
                } else {
                    let k = c(self, 1, i);
                    if !self.b.bin(22, &k) {
                        1
                    } else {
                        let k = c(self, 2, i);
                        if self.b.bin(23, &k) { 2 } else { 3 }
                    }
                };
                p.whole_8x8 &= p.sub[i] == 0;
            }
        }
    }

    fn type_b(&mut self, m: &mut Mb, p: &mut Motion, a: &Mb, t: &Mb, around: &[u32; 6]) {
        let [near, corner, then, soon, mass, busy] = *around;
        let c = |s: &Self, bin: u32| s.plain(5, [bin, near, then, corner, mass, busy, soon, s.qp as u32]);
        let inc = usize::from(a.kind > DIRECT) + usize::from(t.kind > DIRECT);
        p.whole_8x8 = true;
        let k = c(self, inc as u32);
        if !self.b.bin(27 + inc, &k) {
            m.kind = DIRECT;
            return;
        }
        let k = c(self, 3);
        let t = if !self.b.bin(30, &k) {
            let k = c(self, 4);
            1 + usize::from(self.b.bin(32, &k))
        } else {
            let k = c(self, 5);
            let mut bits = usize::from(self.b.bin(31, &k));
            for _ in 0..3 {
                let k = c(self, 6 + bits as u32);
                bits = bits << 1 | usize::from(self.b.bin(32, &k));
            }
            match bits {
                0..8 => bits + 3,
                13 => return,
                14 => 11,
                15 => 22,
                _ => {
                    let k = c(self, 16 + bits as u32);
                    (bits << 1 | usize::from(self.b.bin(32, &k))) - 4
                }
            }
        };
        m.kind = INTER;
        // Lists used by a partition: bit 0 for list 0, bit 1 for list 1.
        let halves = |p: &mut Motion, uses: [u8; 2], first: u8| {
            for l in 0..2 {
                p.uses[l] =
                    if uses[0] >> l & 1 == 1 { first } else { 0 } | if uses[1] >> l & 1 == 1 { 15 ^ first } else { 0 };
            }
        };
        match t {
            1..=3 => halves(p, [t as u8; 2], 15),
            4..=21 => {
                const PAIRS: [[u8; 2]; 9] = [[1, 1], [2, 2], [1, 2], [2, 1], [1, 3], [2, 3], [3, 1], [3, 2], [3, 3]];
                p.shape = 1 + (t & 1);
                halves(p, PAIRS[(t - 4) / 2], if t & 1 == 0 { 3 } else { 5 });
            }
            _ => {
                p.shape = 3;
                for i in 0..4 {
                    self.sub_type_b(p, i, near);
                }
            }
        }
    }

    fn sub_type_b(&mut self, p: &mut Motion, i: usize, near: u32) {
        let c = |s: &Self, bin: u32| s.plain(6, [bin, i as u32, near, 0, 0, 0, 0, 0]);
        let bin = |s: &mut Self, ctx: usize, n: u32| {
            let k = c(s, n);
            s.b.bin(ctx, &k)
        };
        let t = if !bin(self, 36, 0) {
            0
        } else if !bin(self, 37, 1) {
            1 + usize::from(bin(self, 39, 2))
        } else if bin(self, 38, 3) {
            if bin(self, 39, 4) {
                11 + usize::from(bin(self, 39, 5))
            } else {
                let high = usize::from(bin(self, 39, 6));
                7 + 2 * high + usize::from(bin(self, 39, 7))
            }
        } else {
            let high = usize::from(bin(self, 39, 8));
            3 + 2 * high + usize::from(bin(self, 39, 9))
        };
        // Lists used, and shape: 0 = 8x8, 1 = 8x4, 2 = 4x8, 3 = 4x4.
        const TYPES: [(u8, u8); 13] =
            [(0, 0), (1, 0), (2, 0), (3, 0), (1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2), (1, 3), (2, 3), (3, 3)];
        let (uses, shape) = TYPES[t];
        p.sub[i] = shape;
        for l in 0..2 {
            p.uses[l] |= (uses >> l & 1) << i;
        }
        p.whole_8x8 &= if t == 0 { self.h.direct_8x8 } else { shape == 0 };
    }

    fn transform_flag(&mut self, m: &Mb, a: &Mb, t: &Mb, before: &Mb) -> bool {
        let inc = usize::from(a.t8) + usize::from(t.t8);
        let c = self.plain(
            7,
            [
                inc as u32 + 4 * u32::from(m.kind),
                before.t8.into(),
                q(m.cbp.into()),
                (a.kind * 8 + t.kind).into(),
                before.kind.into(),
                self.qp as u32,
                m.cbp.into(),
                0,
            ],
        );
        self.b.bin(399 + inc, &c)
    }

    /// Reads one intra prediction mode and keeps the mode it stands for (clause 8.3.1.1).
    fn intra_mode(&mut self, m: &mut Mb, a: &Mb, t: &Mb, before: &Mb, i: usize) {
        let b = if m.t8 { RASTER[i * 4] } else { RASTER[i] };
        let left = if b & 3 > 0 { Some(m.modes[b - 1]) } else { self.left.map(|_| a.modes[b + 3]) };
        let up = if b >= 4 { Some(m.modes[b - 4]) } else { self.top.map(|_| t.modes[b + 12]) };
        // Neighbours without a mode count as DC (2), and a missing neighbour makes both DC.
        let known = |v: Option<u8>| v.map_or(2, |v| if v == 0 { 2 } else { v - 1 });
        let guess = if left.is_none() || up.is_none() { 2 } else { known(left).min(known(up)) };
        let (l, u) = (left.map_or(10, u32::from), up.map_or(10, u32::from));
        let corner = if b & 3 > 0 && b >= 4 { m.modes[b - 5] } else { 11 };
        let tag = 8 + u32::from(m.t8);
        let v = |bin: u32| [bin, l, u, before.modes[b].into(), corner.into(), i as u32, guess.into(), self.qp as u32];
        let c = self.plain(tag, v(0));
        let mode = if self.b.bin(68, &c) {
            guess
        } else {
            let mut rem = 0u8;
            for k in 0..3 {
                let v = [
                    1 + k * 8 + u32::from(rem),
                    l,
                    u,
                    before.modes[b].into(),
                    corner.into(),
                    i as u32,
                    guess.into(),
                    self.qp as u32,
                ];
                let c = self.plain(tag, v);
                rem |= u8::from(self.b.bin(69, &c)) << k;
            }
            rem + u8::from(rem >= guess)
        };
        if m.t8 {
            for o in [0, 1, 4, 5] {
                m.modes[b + o] = mode + 1;
            }
        } else {
            m.modes[b] = mode + 1;
        }
    }

    fn chroma_mode(&mut self, m: &mut Mb, a: &Mb, t: &Mb) {
        let inc = usize::from(a.chroma_mode > 0) + usize::from(t.chroma_mode > 0);
        while m.chroma_mode < 3 {
            let n = m.chroma_mode;
            let c = self.plain(
                10,
                [
                    n.into(),
                    a.chroma_mode.into(),
                    t.chroma_mode.into(),
                    m.kind.into(),
                    m.modes[0].into(),
                    m.modes[5].into(),
                    m.modes[10].into(),
                    0,
                ],
            );
            if !self.b.bin(64 + if n == 0 { inc } else { 3 }, &c) {
                break;
            }
            m.chroma_mode += 1;
        }
    }

    fn coded_blocks(&mut self, m: &mut Mb, a: &Mb, t: &Mb, before: &Mb) {
        let (la, lt) = (if self.left.is_some() { a.cbp } else { 15 }, if self.top.is_some() { t.cbp } else { 15 });
        // Neighbouring macroblocks by quantised amount of coefficients.
        let mass = |m: &Mb, i: usize| {
            q([0, 1, 4, 5].iter().map(|&o| u32::from(m.count[(i & 1) * 2 + (i >> 1) * 8 + o])).sum())
        };
        for i in 0..4usize {
            let l = if i & 1 == 1 { m.cbp >> (i - 1) } else { la >> (i + 1) } & 1;
            let u = if i & 2 == 2 { m.cbp >> (i - 2) } else { lt >> (i + 2) } & 1;
            let near = if i & 1 == 0 { mass(a, i + 1) } else { 12 + u32::from(l) } * 16
                + if i & 2 == 0 { mass(t, i + 2) } else { 12 + u32::from(u) };
            let c = Cx {
                c: [
                    cx!(11, i, l, u, m.kind),
                    cx!(11, i, m.cbp & 15, l, u),
                    cx!(12, near >> 4, near & 15, i),
                    cx!(13, before.cbp & 15, i, l, u),
                    cx!(14, mass(before, i), near >> 4, near & 15),
                    cx!(15, m.kind, self.qp, l, u),
                    cx!(16, mass(before, i), m.cbp & 15, i),
                    cx!(17, la, lt, i, m.cbp & 15),
                    cx!(18, m.kind, mass(before, i), l, u),
                    cx!(43, i, a.kind, t.kind, m.kind, l, u),
                    cx!(44, near >> 4, near & 15, m.kind, self.qp / 2),
                    cx!(45, m.modes[(i & 1) * 2 + (i >> 1) * 8], m.kind, l, u),
                ],
                sel: 1024 + i as u32,
            };
            let bit = self.b.bin(73 + usize::from(l == 0) + 2 * usize::from(u == 0), &c);
            m.cbp |= u8::from(bit) << i;
        }
        let (ca, ct) = (a.cbp >> 4, t.cbp >> 4);
        let chroma = |m: &Mb| q(m.count[16..].iter().map(|&c| u32::from(c)).sum());
        let near = u32::from(ca * 4 + ct);
        let inc = usize::from(ca > 0) + 2 * usize::from(ct > 0);
        let c = self.plain(
            19,
            [
                near,
                (before.cbp >> 4).into(),
                (m.cbp & 15).into(),
                m.kind.into(),
                self.qp as u32,
                m.chroma_mode.into(),
                chroma(a) * 5 + chroma(t),
                chroma(before),
            ],
        );
        if self.b.bin(77 + inc, &c) {
            let inc = usize::from(ca == 2) + 2 * usize::from(ct == 2);
            let c = self.plain(
                20,
                [
                    near,
                    (before.cbp >> 4).into(),
                    (m.cbp & 15).into(),
                    m.kind.into(),
                    self.qp as u32,
                    m.chroma_mode.into(),
                    chroma(a) * 5 + chroma(t),
                    chroma(before),
                ],
            );
            m.cbp |= 16 << u8::from(self.b.bin(81 + inc, &c));
        }
    }

    fn delta_qp(&mut self, m: &mut Mb, t: &Mb, before: &Mb) -> Result<()> {
        let last = self.dqp;
        // Encoders give the same part of the picture a similar quantiser from picture to picture.
        let (up, then, tilt) = if B::MODEL {
            let shift = self.h.qp - self.prev.map_or(self.h.qp, |f| f.qp);
            let then = near(i32::from(before.qp) + shift, self.qp);
            let old_left = self.prev.filter(|_| self.addr > 0).map_or(self.qp, |f| i32::from(f.mb[self.addr - 1].qp));
            (if t.kind > 0 { near(t.qp.into(), self.qp) } else { 25 }, then, near(before.qp.into(), old_left))
        } else {
            (0, 0, 0)
        };
        let mut n = 0u32;
        loop {
            let c = self
                .plain(21, [n.min(40), then, up, tilt, last.into(), m.kind.into(), q(m.cbp.into()), self.qp as u32]);
            let ctx = match n {
                0 => 60 + usize::from(last),
                1 => 62,
                _ => 63,
            };
            if !self.b.bin(ctx, &c) {
                break;
            }
            n += 1;
            if n > 104 {
                return corrupt("quantiser change");
            }
        }
        self.dqp = n > 0;
        let delta = if n & 1 == 1 { (n as i32 + 1) / 2 } else { -(n as i32 / 2) };
        self.qp = (self.qp + delta + 52).rem_euclid(52);
        m.qp = self.qp as i8;
        Ok(())
    }

    fn motion(&mut self, m: &mut Mb, p: &Motion, a: &Mb, t: &Mb) -> Result<()> {
        // Partitions as (first 4x4 block, width, height), in 4x4 units.
        let parts: &[(usize, usize, usize)] = match p.shape {
            0 => &[(0, 4, 4)],
            1 => &[(0, 4, 2), (8, 4, 2)],
            2 => &[(0, 2, 4), (2, 2, 4)],
            _ => &[(0, 2, 2), (2, 2, 2), (8, 2, 2), (10, 2, 2)],
        };
        let eighth = |b: usize| (b & 2) >> 1 | (b & 8) >> 2;
        let mut index = [[0u8; 4]; 2];
        for l in 0..2 {
            for (n, &(b, w, h)) in parts.iter().enumerate() {
                if self.h.refs[l] < 2 || p.uses[l] >> eighth(b) & 1 == 0 {
                    continue;
                }
                let e = eighth(b);
                let ra = if e & 1 == 1 { m.refs[l] >> (e - 1) } else { a.refs[l] >> (e + 1) } & 1;
                let rt = if e & 2 == 2 { m.refs[l] >> (e - 2) } else { t.refs[l] >> (e + 2) } & 1;
                let mut ctx = usize::from(ra + 2 * rt);
                let mut v = 0u8;
                loop {
                    let c = self.plain(
                        22,
                        [
                            v.into(),
                            (ra + 2 * rt).into(),
                            (l * 4 + p.shape) as u32,
                            index[l][n.saturating_sub(1)].into(),
                            n as u32,
                            index[0][n].into(),
                            0,
                            0,
                        ],
                    );
                    if !self.b.bin(54 + ctx, &c) {
                        break;
                    }
                    ctx = (ctx >> 2) + 4;
                    v += 1;
                    if v >= 32 {
                        return corrupt("reference index");
                    }
                }
                index[l][n] = v;
                if v > 0 {
                    for y in 0..h / 2 {
                        for x in 0..w / 2 {
                            m.refs[l] |= 1 << (e + x + y * 2);
                        }
                    }
                }
            }
        }
        for l in 0..2 {
            for (n, &(b, w, h)) in parts.iter().enumerate() {
                if p.uses[l] >> eighth(b) & 1 == 0 {
                    continue;
                }
                let (w, h) = match p.sub[n] {
                    0 => (w, h),
                    1 => (2, 1),
                    2 => (1, 2),
                    _ => (1, 1),
                };
                let (cols, rows) = if p.shape == 3 { (2 / w, 2 / h) } else { (1, 1) };
                for y in 0..rows {
                    for x in 0..cols {
                        self.vector(m, a, t, l, b + x * w + y * h * 4, w, h, index[l][n])?;
                    }
                }
            }
        }
        Ok(())
    }

    fn vector(&mut self, m: &mut Mb, a: &Mb, t: &Mb, l: usize, b: usize, w: usize, h: usize, index: u8) -> Result<()> {
        let left = if b & 3 > 0 { m.mvd[l][b - 1] } else { a.mvd[l][b + 3] };
        let up = if b >= 4 { m.mvd[l][b - 4] } else { t.mvd[l][b + 12] };
        let left_sign = if b & 3 > 0 { m.mvd_sign[l][b - 1] } else { a.mvd_sign[l][b + 3] };
        let up_sign = if b >= 4 { m.mvd_sign[l][b - 4] } else { t.mvd_sign[l][b + 12] };
        let mut d = [0u8; 2];
        let mut signs = 0u8;
        for k in 0..2 {
            let sum = u32::from(left[k]) + u32::from(up[k]);
            let base = 40 + 7 * k;
            let inc = usize::from(sum > 2) + usize::from(sum > 32);
            let other = q(if k == 1 { d[0].into() } else { (left[1] + up[1]).into() });
            let shape = (w * 4 + h) as u32;
            let mut v = 0u32;
            loop {
                let bin = v.min(9) + 16 * k as u32;
                let c = if B::MODEL {
                    Cx {
                        c: [
                            cx!(24, bin, sum),
                            cx!(25, bin, q(left[k].into()), q(up[k].into())),
                            cx!(26, bin, other, q(sum)),
                            cx!(27, bin, shape, l, q(sum)),
                            cx!(28, bin, index, l, self.h.kind as usize),
                            cx!(29, bin, other, shape),
                            cx!(30, bin, q(left[k].into()), q(up[k].into()), other),
                            cx!(31, bin, q(left[k ^ 1].into()), q(up[k ^ 1].into()), other),
                            cx!(32, bin, self.qp, q(sum)),
                            cx!(33, bin, b, shape, q(sum)),
                            cx!(34, bin, left[k], up[k]),
                            cx!(35, bin, m.kind, l, q(m.mvd[0][b][k].into()), q(sum)),
                        ],
                        sel: 1024 + bin,
                    }
                } else {
                    Cx::default()
                };
                let ctx = if v == 0 { inc } else { (v as usize + 2).min(6) };
                if !self.b.bin(base + ctx, &c) {
                    break;
                }
                v += 1;
                if v == 9 {
                    v += self.suffix(3, 1 + k as u32)?;
                    break;
                }
            }
            if v > 0 {
                let (ls, us) = (left_sign >> (2 * k) & 3, up_sign >> (2 * k) & 3);
                let c = self.plain(
                    46,
                    [
                        k as u32,
                        (ls * 4 + us).into(),
                        q(v),
                        signs.into(),
                        q(left[k].into()),
                        q(up[k].into()),
                        (left_sign >> (2 - 2 * k) & 3).into(),
                        l as u32,
                    ],
                );
                signs |= (1 | u8::from(self.b.sign(MVD_SIGN, &c)) << 1) << (2 * k);
            }
            d[k] = v.min(70) as u8;
        }
        for y in 0..h {
            m.mvd[l][b + y * 4..][..w].fill(d);
            m.mvd_sign[l][b + y * 4..][..w].fill(signs);
        }
        Ok(())
    }

    /// Exp-Golomb suffix of order `k`.
    fn suffix(&mut self, mut k: u32, tag: u32) -> Result<u32> {
        let mut v = 0;
        let first = k;
        while self.b.bypass(tag << 8 | k) {
            v += 1 << k;
            k += 1;
            if k > first + 20 {
                return corrupt("Exp-Golomb suffix");
            }
        }
        for i in (0..k).rev() {
            let hint = if i + 1 == k { tag << 8 | 64 | k } else { 0 };
            v += u32::from(self.b.bypass(hint)) << i;
        }
        Ok(v)
    }

    fn residual(&mut self, m: &mut Mb) -> Result<()> {
        if m.kind == I16 {
            self.block(m, LUMA_DC, 0)?;
        }
        for i in 0..4 {
            if m.cbp >> i & 1 == 0 {
                continue;
            }
            if m.t8 {
                self.block(m, LUMA8, RASTER[i * 4])?;
            } else {
                for j in 0..4 {
                    self.block(m, if m.kind == I16 { LUMA_AC } else { LUMA4 }, RASTER[i * 4 + j])?;
                }
            }
        }
        if m.cbp >> 4 > 0 {
            self.block(m, CHROMA_DC, 16)?;
            self.block(m, CHROMA_DC, 20)?;
        }
        if m.cbp >> 4 == 2 {
            for b in 16..24 {
                self.block(m, CHROMA_AC, b)?;
            }
        }
        Ok(())
    }

    fn block(&mut self, m: &mut Mb, cat: usize, block: usize) -> Result<()> {
        let n = LEN[cat];
        // Neighbouring block as (macroblock, block), left and top.
        let beside = |edge: bool, mb: Option<usize>, outside: usize, inside: usize| {
            if edge { mb.map(|i| (i, outside)) } else { Some((self.addr, inside)) }
        };
        let step = if cat == LUMA8 { 2 } else { 1 };
        let (la, lt) = match cat {
            LUMA_DC | CHROMA_DC => (self.left.map(|i| (i, block)), self.top.map(|i| (i, block))),
            CHROMA_AC => (
                beside(block & 1 == 0, self.left, block + 1, block.wrapping_sub(1)),
                beside(block & 2 == 0, self.top, block + 2, block.wrapping_sub(2)),
            ),
            _ => (
                beside(block & 3 == 0, self.left, block + 4 - step, block.wrapping_sub(step)),
                beside(block < 4, self.top, block + 16 - 4 * step, block.wrapping_sub(4 * step)),
            ),
        };
        let intra = m.kind >= I4;
        let here = *m;
        let of = |s: &Self, i: usize| if i == s.addr { here } else { s.cur.mb[i] };
        let coded = |s: &Self, n: Option<(usize, usize)>| match (n, cat) {
            (None, _) => intra,
            (Some((i, _)), LUMA_DC) => of(s, i).dc & 1 != 0,
            (Some((i, b)), CHROMA_DC) => of(s, i).dc >> (1 + (b - 16) / 4) & 1 != 0,
            (Some((i, b)), _) => of(s, i).nz >> b & 1 != 0,
        };

        // Magnitudes in the same positions of the left, top and previous-picture blocks.
        let (mut va, mut vt, mut vp, mut vu) = ([0u8; 64], [0u8; 64], [0u8; 64], [0u8; 64]);
        // Their signs for the lowest frequencies, two bits per block.
        let mut signs = [0u8; LOW];
        let mut counts = [0u32; 4];
        if B::MODEL {
            let mut load = |coef: &[i8], mb: usize, b: usize, v: &mut [u8; 64], slot: u32| {
                let c = &coef[mb * COEFS..][..COEFS];
                let mut total = 0;
                for (i, v) in v[..n].iter_mut().enumerate() {
                    *v = c[place(cat, b, i)].unsigned_abs();
                    total += u32::from(*v > 0);
                }
                for (i, s) in signs.iter_mut().enumerate().take(n) {
                    let c = c[place(cat, b, i)];
                    *s |= (u8::from(c != 0) | u8::from(c < 0) << 1) << (2 * slot);
                }
                total
            };
            if let Some((i, b)) = la {
                counts[0] = load(&self.cur.coef, i, b, &mut va, 0);
            }
            if let Some((i, b)) = lt {
                counts[1] = load(&self.cur.coef, i, b, &mut vt, 1);
            }
            if let Some(f) = self.prev {
                counts[2] = load(&f.coef, self.addr, block, &mut vp, 2);
            }
            if block >= 20 {
                counts[3] = load(&self.cur.coef, self.addr, block - 4, &mut vu, 3);
            } else if let Some(tl) = self.top.filter(|_| self.left.is_some() && block < 16) {
                // For luma the fourth reference is the diagonal macroblock's block in the same place.
                counts[3] = load(&self.cur.coef, tl - 1, block, &mut vu, 3);
            }
        }
        let kind = u32::from(m.kind - 2) + if self.h.kind == SliceKind::B { 5 } else { 0 };
        let qp = self.qp as u32;
        let cat_kind = cat as u32 * 10 + kind;
        // Prediction direction: it decides which frequencies are left over.
        let mode = if block < 16 { u32::from(m.modes[block]) } else { u32::from(m.chroma_mode) + 10 };

        if cat != LUMA8 {
            let (ca, ct) = (coded(self, la), coded(self, lt));
            let inc = usize::from(ca) + 2 * usize::from(ct);
            let done = m.nz.count_ones();
            let c = if B::MODEL {
                let [a, t, p, u] = counts.map(q);
                Cx {
                    c: [
                        cx!(33, cat_kind, inc, a, t),
                        cx!(34, cat_kind, a + t, p),
                        cx!(35, cat_kind, u, a, t),
                        cx!(36, cat_kind, qp, inc),
                        cx!(37, cat, block, inc, p),
                        cx!(38, cat_kind, done, inc),
                        cx!(39, cat, a, t, p, u),
                        cx!(40, cat_kind, m.cbp & 15, block, inc),
                        cx!(41, cat_kind, q(va[0].into()), q(vt[0].into()), p),
                        cx!(42, cat_kind, mode, inc, block),
                        cx!(43, cat_kind, mode, a, t),
                        cx!(44, cat_kind, qp, a + t + p),
                    ],
                    sel: 384 + cat_kind,
                }
            } else {
                Cx::default()
            };
            if !self.b.bin(CBF[cat] + inc, &c) {
                return Ok(());
            }
        }

        // Energy around each position, and nonzero neighbours from each position on.
        let (mut energy, mut after, mut later) = ([0u32; 65], [0u32; 66], [0u32; 66]);
        if B::MODEL {
            for i in 0..n {
                let s = |v: &[u8; 64], w: u32| {
                    let g = |j: usize| u32::from(v[j].min(40));
                    w * (2 * g(i) + if i > 0 { g(i - 1) } else { 0 } + if i + 1 < n { g(i + 1) } else { 0 })
                };
                energy[i] = s(&va, 2) + s(&vt, 2) + s(&vp, 1) + s(&vu, if block >= 20 { 3 } else { 1 });
            }
            for i in (0..n).rev() {
                after[i] = after[i + 1] + u32::from(va[i] > 0) + u32::from(vt[i] > 0);
                later[i] = later[i + 1] + u32::from(vp[i] > 0) + u32::from(vu[i] > 0);
            }
        }

        let mut sig = 0u64;
        let (mut count, mut history) = (0u32, 0u32);
        // Significant positions by frequency, with a border so that neighbours need no checks.
        let mut grid = [0u8; 100];
        let cell = |i: usize| match cat {
            LUMA8 => {
                let r = ZIGZAG8[i] as usize;
                (r >> 3) * 10 + (r & 7) + 11
            }
            LUMA_DC | LUMA4 => {
                let r = ZIGZAG4[i] as usize;
                (r >> 2) * 10 + (r & 3) + 11
            }
            CHROMA_DC => 11 + i,
            _ => {
                let r = ZIGZAG4[i + 1] as usize;
                (r >> 2) * 10 + (r & 3) + 11
            }
        };
        let tag = cat as u32;
        let mut i = 0;
        while i < n - 1 {
            let (si, li) = match cat {
                LUMA8 => (SIG8[i] as usize, LAST8[i] as usize),
                CHROMA_DC => (i.min(2), i.min(2)),
                _ => (i, i),
            };
            let at = i as u32;
            let mut c = Cx::default();
            if B::MODEL {
                let g = cell(i);
                let two = |k: usize| u32::from(grid[k] > 0);
                let shape = two(g - 1) | two(g - 10) << 1 | two(g - 11) << 2 | two(g - 9) << 3 | two(g + 9) << 4;
                let far = if g > 21 { two(g - 20) } else { 0 } + if g % 10 > 2 { two(g - 2) } else { 0 };
                let e = energy[i];
                let near = |v: &[u8; 64]| u32::from(v[i].min(3));
                let c4 = count.min(12);
                c = Cx {
                    c: [
                        cx!(42 + tag, at, c4, history & 3),
                        cx!(48 + tag, at, near(&va) * 4 + near(&vt), near(&vp) * 4 + near(&vu)),
                        cx!(54 + tag, at, q(e), history & 1, count.min(3)),
                        cx!(60, tag, at, q(after[i]), count.min(7)),
                        cx!(61, cat_kind, at, qp),
                        cx!(62, tag, at, shape, far),
                        cx!(63, tag, at, q(later[i]), near(&vp) * 4 + near(&va) + near(&vt)),
                        cx!(0, cat_kind, e.min(60), shape & 3, history & 7),
                        cx!(1, tag, q(e), q(after[i]), q(later[i]), c4),
                        cx!(20, cat_kind, mode, at, shape & 7),
                        cx!(21, tag, at, q(e), shape, mode),
                        cx!(22, tag, at, c4, q(after[i]), q(e), shape & 3),
                    ],
                    sel: tag << 6 | at,
                };
            }
            let s = self.b.bin(SIG[cat] + si, &c);
            history = history << 1 | u32::from(s);
            if s {
                sig |= 1 << i;
                count += 1;
                grid[cell(i)] = 1;
                if B::MODEL {
                    let (rest, rp) = (after[i + 1], later[i + 1]);
                    let c4 = count.min(20);
                    c = Cx {
                        c: [
                            cx!(2, tag, at, c4),
                            cx!(3, tag, at, q(rest), q(rp)),
                            cx!(4, cat_kind, at, qp),
                            cx!(5, tag, c4, q(rest), q(rp)),
                            cx!(6, tag, at, history & 15),
                            cx!(7, tag, c4, q(counts[0]), q(counts[1])),
                            cx!(8, tag, c4, q(counts[2]), q(counts[3])),
                            cx!(9, cat_kind, at, q(energy[i + 1])),
                            cx!(10, tag, at, c4, q(rest + rp)),
                            cx!(23, cat_kind, mode, at),
                            cx!(24, tag, c4, at, q(energy[i + 1]), q(rest)),
                            cx!(25, tag, m.count[block.saturating_sub(1)], c4, at),
                        ],
                        sel: 448 + (tag << 6 | at),
                    };
                }
                if self.b.bin(LAST[cat] + li, &c) {
                    break;
                }
            }
            i += 1;
        }
        if i == n - 1 {
            sig |= 1 << i;
            count += 1;
        }

        let (mut ones, mut large) = (0usize, 0usize);
        let (mut sum, mut last, mut last2, mut left) = (0u32, 0u32, 0u32, count);
        // Signs of the coefficients already read in this block.
        let mut before = 0u32;
        grid = [0; 100];
        let start = self.addr * COEFS;
        while sig != 0 {
            let i = 63 - sig.leading_zeros() as usize;
            sig ^= 1 << i;
            left -= 1;
            let g = cell(i);
            let (near, diag) = if B::MODEL {
                (
                    u32::from(grid[g + 1]) + u32::from(grid[g + 10]),
                    u32::from(grid[g + 11]) + u32::from(grid[g + 9]) + if g > 10 { u32::from(grid[g - 9]) } else { 0 },
                )
            } else {
                (0, 0)
            };
            let (first, more) =
                (if large > 0 { 0 } else { (ones + 1).min(4) }, 5 + large.min(if cat == CHROMA_DC { 3 } else { 4 }));
            let at = i as u32;
            let mut v = 1u32;
            loop {
                let bin = v.min(14);
                let c = if B::MODEL {
                    let e = energy[i];
                    let avg = if count > left + 1 { sum * 2 / (count - left - 1) } else { 0 };
                    Cx {
                        c: [
                            cx!(11, tag, bin, at, first),
                            cx!(12, tag, bin, q(va[i].into()), q(vt[i].into())),
                            cx!(13, tag, bin, e.min(60), q(near)),
                            cx!(14, tag, bin, q(near), q(diag), at / 4),
                            cx!(15, tag, bin, last.min(15), last2.min(15)),
                            cx!(16, cat_kind, bin, at, qp),
                            cx!(17, tag, bin, q(vp[i].into()), q(vu[i].into()), q(near)),
                            cx!(18, tag, bin, count, left),
                            cx!(19, tag, bin, q(e), q(avg), q(near + diag)),
                            cx!(26, cat_kind, bin, mode, at),
                            cx!(27, cat_kind, bin, qp, q(sum), first),
                            cx!(28, tag, bin, at, q(e), q(near)),
                        ],
                        sel: 896 + (tag * 15 + bin),
                    }
                } else {
                    Cx::default()
                };
                if !self.b.bin(ABS[cat] + if v == 1 { first } else { more }, &c) {
                    break;
                }
                v += 1;
                if v == 15 {
                    v += self.suffix(0, 3)?;
                    break;
                }
            }
            if v == 1 {
                ones += 1
            } else {
                large += 1
            }
            let c = if B::MODEL && i < LOW {
                let (all, size) = (u32::from(signs[i]), v.min(4));
                let (l, u, p, o) = (all & 3, all >> 2 & 3, all >> 4 & 3, all >> 6 & 3);
                let (ls, us) = (q(va[i].into()).min(5), q(vt[i].into()).min(5));
                Cx {
                    c: [
                        cx!(29, cat_kind, at, l, u),
                        cx!(30, cat_kind, at, l, u, o),
                        cx!(31, tag, at, l, u, size),
                        cx!(32, tag, at, l, ls, size),
                        cx!(33, tag, at, u, us, size),
                        cx!(34, cat_kind, at, p),
                        cx!(35, cat_kind, at, o, size),
                        cx!(36, cat_kind, at, mode, l, u),
                        cx!(37, tag, at, l, u, ls, us),
                        cx!(38, cat_kind, at, before, size),
                        cx!(39, tag, at, l, u, p, o),
                        cx!(40, cat_kind, at, l, u, before),
                    ],
                    sel: 1024 + at,
                }
            } else {
                Cx::default()
            };
            let negative = if i < LOW { self.b.sign(COEF_SIGN, &c) } else { self.b.bypass(0) };
            before = before * 3 % 27 + 1 + u32::from(negative);
            sum += v;
            last2 = last;
            last = v;
            grid[g] = v.min(60) as u8;
            let kept = v.min(127) as i8;
            self.cur.coef[start + place(cat, block, i)] = if negative { -kept } else { kept };
        }

        match cat {
            LUMA_DC => m.dc |= 1,
            CHROMA_DC => m.dc |= 2 << ((block - 16) / 4),
            LUMA8 => {
                m.nz |= 0b11_0011 << block;
                for o in [0, 1, 4, 5] {
                    m.count[block + o] = count.div_ceil(4) as u8;
                }
            }
            _ => {
                m.nz |= 1 << block;
                m.count[block] = count as u8;
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Motion {
    /// 0 = 16x16, 1 = 16x8, 2 = 8x16, 3 = 8x8 with sub-partitions.
    shape: usize,
    sub: [u8; 4],
    /// Per list, the 8x8 blocks that are predicted from it with explicit motion.
    uses: [u8; 2],
    whole_8x8: bool,
}

const _: () = assert!(CONTEXTS == 12);
