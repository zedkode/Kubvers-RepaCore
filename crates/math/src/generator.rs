//! The instruction set of `Generated` nodes. A program is data, not code: it has no loops, no
//! addresses and no access to anything but its own state, and the caller fixes the output length.

use repacore_core::bytes::{Reader, put_blob, put_uv};
use repacore_core::{Result, corrupt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// Repeats a byte string; bit-level periods become byte periods of at most 8 cycles.
    Periodic(Vec<u8>),
    /// Integer polynomial given by its initial finite differences (order 1 is an arithmetic
    /// progression). Words of `width` bytes, wrapping.
    Poly { width: u8, big: bool, diffs: Vec<u64> },
    /// x' = a x + c modulo 2^(8 width); c = 0 is a geometric progression.
    Affine { width: u8, big: bool, x: u64, a: u64, c: u64 },
    /// Linear recurrence over GF(2): each word is the XOR of earlier words selected by `taps`.
    /// Covers LFSRs and the whole xorshift family without knowing which generator it was.
    XorRecurrence { width: u8, taps: Vec<u16>, init: Vec<u64> },
    /// SplitMix64 output for a state that advances by `gamma`.
    SplitMix { state: u64, gamma: u64 },
    /// Interleaved columns of a record, each with its own polynomial.
    Columns(Vec<Program>),
}

const MAX_ORDER: usize = 5;
const MAX_TAPS: usize = 1024;
const MAX_PERIOD: usize = 1 << 16;

fn mask(width: u8) -> u64 {
    u64::MAX >> (64 - 8 * u32::from(width))
}

fn word(d: &[u8], width: u8, big: bool, i: usize) -> Option<u64> {
    let w = width as usize;
    let b = d.get(i * w..(i + 1) * w)?;
    let f = |v: u64, &x: &u8| v << 8 | u64::from(x);
    Some(if big { b.iter().fold(0, f) } else { b.iter().rev().fold(0, f) })
}

fn put_word(out: &mut Vec<u8>, v: u64, width: u8, big: bool) {
    let end = out.len() + width as usize;
    // Always eight bytes, then cut: a copy of unknown length is several times slower.
    out.extend_from_slice(&if big { (v << (64 - 8 * u32::from(width))).to_be_bytes() } else { v.to_le_bytes() });
    out.truncate(end);
}

fn splitmix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn inverse(a: u64) -> u64 {
    // Newton iteration for the inverse of an odd number modulo 2^64.
    (0..6).fold(a, |x, _| x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x))))
}

fn unsplitmix(mut z: u64) -> u64 {
    let unshift = |z: u64, s: u32| {
        let mut x = z;
        for _ in 0..64 / s {
            x = z ^ x >> s;
        }
        x
    };
    z = unshift(z, 31).wrapping_mul(inverse(0x94d0_49bb_1331_11eb));
    z = unshift(z, 27).wrapping_mul(inverse(0xbf58_476d_1ce4_e5b9));
    unshift(z, 30)
}

impl Program {
    pub fn encode(&self, o: &mut Vec<u8>) {
        match self {
            Self::Periodic(p) => {
                o.push(0);
                put_blob(o, p);
            }
            Self::Poly { width, big, diffs } => {
                o.extend([1, *width, u8::from(*big), diffs.len() as u8]);
                diffs.iter().for_each(|&d| put_uv(o, d));
            }
            Self::Affine { width, big, x, a, c } => {
                o.extend([2, *width, u8::from(*big)]);
                [x, a, c].into_iter().for_each(|&v| put_uv(o, v));
            }
            Self::XorRecurrence { width, taps, init } => {
                o.extend([3, *width]);
                put_uv(o, init.len() as u64);
                let mut bits = vec![0u8; init.len().div_ceil(8)];
                taps.iter().for_each(|&t| bits[t as usize / 8] |= 1 << (t % 8));
                o.extend(bits);
                init.iter().for_each(|&v| put_word(o, v, *width, false));
            }
            Self::SplitMix { state, gamma } => {
                o.push(4);
                o.extend(state.to_le_bytes());
                o.extend(gamma.to_le_bytes());
            }
            Self::Columns(c) => {
                o.extend([5, c.len() as u8]);
                c.iter().for_each(|p| p.encode(o));
            }
        }
    }

    pub fn decode(r: &mut Reader) -> Result<Self> {
        Self::decode_at(r, 0)
    }

    fn decode_at(r: &mut Reader, depth: u8) -> Result<Self> {
        let width = |r: &mut Reader| match r.u8()? {
            w @ (1 | 2 | 4 | 8) => Ok(w),
            _ => corrupt("word width"),
        };
        Ok(match r.u8()? {
            0 => match r.blob()? {
                [] => return corrupt("empty period"),
                p if p.len() > MAX_PERIOD => return corrupt("period"),
                p => Self::Periodic(p.to_vec()),
            },
            1 => {
                let (w, big, n) = (width(r)?, r.u8()? != 0, r.u8()? as usize);
                if n == 0 || n > MAX_ORDER {
                    return corrupt("polynomial order");
                }
                let diffs = (0..n).map(|_| Ok(r.uv()? & mask(w))).collect::<Result<_>>()?;
                Self::Poly { width: w, big, diffs }
            }
            2 => Self::Affine { width: width(r)?, big: r.u8()? != 0, x: r.uv()?, a: r.uv()?, c: r.uv()? },
            3 => {
                let (w, n) = (width(r)?, r.uv_usize()?);
                if n == 0 || n > MAX_TAPS {
                    return corrupt("recurrence length");
                }
                let bits = r.take(n.div_ceil(8))?;
                let taps: Vec<u16> = (0..n as u16).filter(|&t| bits[t as usize / 8] >> (t % 8) & 1 == 1).collect();
                let words = r.take(n * w as usize)?;
                let init = (0..n).filter_map(|i| word(words, w, false, i)).collect();
                Self::XorRecurrence { width: w, taps, init }
            }
            4 => Self::SplitMix { state: u64::from_le_bytes(r.array()?), gamma: u64::from_le_bytes(r.array()?) },
            5 if depth == 0 => {
                let n = r.u8()?;
                if n == 0 {
                    return corrupt("record without columns");
                }
                let columns = (0..n).map(|_| Self::decode_at(r, 1)).collect::<Result<Vec<_>>>()?;
                if columns.iter().any(|c| !matches!(c, Self::Poly { .. })) {
                    return corrupt("unsupported column generator");
                }
                Self::Columns(columns)
            }
            _ => return corrupt("unknown generator"),
        })
    }
}

/// A running program.
pub struct Generator {
    p: Program,
    pos: usize,
    pending: Vec<u8>,
}

impl Generator {
    pub fn new(p: Program) -> Self {
        Self { p, pos: 0, pending: Vec::new() }
    }

    fn step(p: &mut Program, pos: &mut usize, out: &mut Vec<u8>) {
        match p {
            Program::Periodic(b) => out.extend_from_slice(b),
            Program::Poly { width, big, diffs } => {
                put_word(out, diffs[0], *width, *big);
                for i in 1..diffs.len() {
                    diffs[i - 1] = diffs[i - 1].wrapping_add(diffs[i]) & mask(*width);
                }
            }
            Program::Affine { width, big, x, a, c } => {
                *x &= mask(*width);
                put_word(out, *x, *width, *big);
                *x = x.wrapping_mul(*a).wrapping_add(*c) & mask(*width);
            }
            Program::XorRecurrence { width, taps, init } => {
                // `init` is a ring buffer that starts at `pos`.
                let n = init.len();
                put_word(out, init[*pos], *width, false);
                let next = taps.iter().fold(0, |v, &t| v ^ init[(*pos + t as usize) % n]);
                init[*pos] = next;
                *pos = (*pos + 1) % n;
            }
            Program::SplitMix { state, gamma } => {
                out.extend_from_slice(&splitmix(*state).to_le_bytes());
                *state = state.wrapping_add(*gamma);
            }
            Program::Columns(c) => c.iter_mut().for_each(|p| Self::step(p, &mut 0, out)),
        }
    }

    /// Appends exactly `n` more bytes to `out`.
    pub fn fill(&mut self, n: usize, out: &mut Vec<u8>) {
        // A constant byte, such as an empty region: nothing is ever pending, each step makes one byte.
        if let Program::Poly { width: 1, diffs, .. } = &self.p
            && let [value] = diffs[..]
        {
            return out.resize(out.len() + n, value as u8);
        }
        while self.pending.len() < n {
            Self::step(&mut self.p, &mut self.pos, &mut self.pending);
        }
        out.extend(self.pending.drain(..n));
    }
}

/// Bytes of `d` reproduced exactly by `p`.
pub fn covered(p: &Program, d: &[u8]) -> usize {
    let mut g = Generator::new(p.clone());
    let (mut at, mut buf) = (0, Vec::new());
    while at < d.len() {
        let n = (d.len() - at).min(if at == 0 { 512 } else { 1 << 16 });
        buf.clear();
        g.fill(n, &mut buf);
        if buf != d[at..at + n] {
            return at + (0..n).find(|&i| buf[i] != d[at + i]).unwrap_or(n);
        }
        at += n;
    }
    at
}

/// Looks for a generator that reproduces a long prefix of `d`. The result is always verified byte
/// by byte; the search looks at a bounded probe, so its cost does not depend on the input length.
pub fn find(d: &[u8]) -> Option<(Program, usize)> {
    const LEAST: usize = 256;
    if d.len() < LEAST {
        return None;
    }
    let mut best: Option<(Program, usize)> = None;
    let mut consider = |p: Option<Program>| {
        if let Some(p) = p {
            let n = covered(&p, d);
            let mut code = Vec::new();
            p.encode(&mut code);
            if n >= LEAST && code.len() * 8 < n && best.as_ref().is_none_or(|b| n > b.1) {
                best = Some((p, n));
            }
        }
    };
    for width in [1u8, 2, 4, 8] {
        for big in [false, true] {
            if width > 1 || !big {
                consider(poly(d, width, big));
                consider(affine(d, width, big));
            }
        }
    }
    consider(split(d));
    consider(periodic(d));
    consider(columns(d));
    if best.is_none() {
        let mut consider = |p: Option<Program>| {
            if let Some(p) = p {
                let n = covered(&p, d);
                let mut code = Vec::new();
                p.encode(&mut code);
                if code.len() * 8 < n && best.as_ref().is_none_or(|b| n > b.1) {
                    best = Some((p, n));
                }
            }
        };
        consider(recurrence(d, 8));
        consider(recurrence(d, 4));
    }
    best
}

fn differences(mut v: Vec<u64>, width: u8) -> Option<Vec<u64>> {
    let mut diffs = Vec::new();
    while diffs.len() < MAX_ORDER {
        diffs.push(v[0]);
        v = v.windows(2).map(|p| p[1].wrapping_sub(p[0]) & mask(width)).collect();
        if v.iter().all(|&x| x == 0) {
            return Some(diffs);
        }
    }
    None
}

fn poly(d: &[u8], width: u8, big: bool) -> Option<Program> {
    let v: Vec<u64> = (0..16).map_while(|i| word(d, width, big, i)).collect();
    differences(v, width).map(|diffs| Program::Poly { width, big, diffs })
}

fn affine(d: &[u8], width: u8, big: bool) -> Option<Program> {
    let v: Vec<u64> = (0..12).map_while(|i| word(d, width, big, i)).collect();
    let m = mask(width);
    // Differences obey d' = a d. With d = 2^t * odd, `a` matters only modulo 2^(bits - t).
    let (p, q) = (v[1].wrapping_sub(v[0]) & m, v[2].wrapping_sub(v[1]) & m);
    if p == 0 {
        return None;
    }
    let t = p.trailing_zeros();
    let a = (q >> t).wrapping_mul(inverse(p >> t)) & m >> t;
    let c = v[1].wrapping_sub(v[0].wrapping_mul(a)) & m;
    let ok = v.windows(2).all(|w| w[0].wrapping_mul(a).wrapping_add(c) & m == w[1]);
    ok.then_some(Program::Affine { width, big, x: v[0], a, c })
}

fn split(d: &[u8]) -> Option<Program> {
    let s: Vec<u64> = (0..3).map_while(|i| word(d, 8, false, i)).map(unsplitmix).collect();
    let gamma = s[1].wrapping_sub(s[0]);
    (s[2].wrapping_sub(s[1]) == gamma).then_some(Program::SplitMix { state: s[0], gamma })
}

fn periodic(d: &[u8]) -> Option<Program> {
    let window = &d[..d.len().min(2 * MAX_PERIOD)];
    let head = &window[..16];
    let mut from = 1;
    for _ in 0..64 {
        let at = from + window[from..].windows(16).position(|w| w == head)?;
        if at > MAX_PERIOD {
            return None;
        }
        let n = window.len() - at;
        if window[at..] == window[..n] {
            return Some(Program::Periodic(window[..at].to_vec()));
        }
        from = at + 1;
    }
    None
}

/// Records of up to 64 bytes whose fields are constants, counters or low-degree polynomials.
fn columns(d: &[u8]) -> Option<Program> {
    const ROWS: usize = 16;
    for stride in 2..=64usize {
        if d.len() < stride * ROWS {
            return None;
        }
        let (mut at, mut found) = (0, Vec::new());
        'fields: while at < stride {
            for width in [8u8, 4, 2, 1] {
                for big in [false, true] {
                    if at + width as usize > stride || (width == 1 && big) {
                        continue;
                    }
                    let v = (0..ROWS).filter_map(|r| word(&d[r * stride + at..], width, big, 0)).collect();
                    if let Some(diffs) = differences(v, width).filter(|x| x.len() <= 3) {
                        found.push(Program::Poly { width, big, diffs });
                        at += width as usize;
                        continue 'fields;
                    }
                }
            }
            break;
        }
        if at == stride {
            return Some(Program::Columns(found));
        }
    }
    None
}

/// Berlekamp-Massey on the lowest bit of each word. Every bit of the state of a GF(2)-linear
/// generator satisfies the same recurrence, so the one found here is then checked on whole words.
fn recurrence(d: &[u8], width: u8) -> Option<Program> {
    let n = (d.len() / width as usize).min(2 * MAX_TAPS + 64);
    let bit: Vec<bool> = (0..n).filter_map(|i| word(d, width, false, i)).map(|v| v & 1 == 1).collect();
    let words = n / 64 + 2;
    // Reversed history as a bitset: bit j of `past` is s[i - j].
    let (mut c, mut b, mut past) = (vec![0u64; words], vec![0u64; words], vec![0u64; words]);
    c[0] = 1;
    b[0] = 1;
    let (mut l, mut m) = (0usize, 1usize);
    for (i, &s) in bit.iter().enumerate() {
        shift_left(&mut past, 1);
        past[0] |= u64::from(s);
        let parity = c.iter().zip(&past).fold(0, |p, (a, b)| p ^ a & b).count_ones() & 1;
        if parity == 1 {
            let t = c.clone();
            let mut bs = b.clone();
            shift_left(&mut bs, m);
            c.iter_mut().zip(&bs).for_each(|(a, b)| *a ^= b);
            if 2 * l <= i {
                l = i + 1 - l;
                b = t;
                m = 0;
            }
        }
        m += 1;
        // Random data keeps l near i / 2: give up as soon as that is clear.
        if l > MAX_TAPS || (i > 300 && i < 330 && l > 140 && n < 700) {
            return None;
        }
    }
    if l == 0 || 2 * l + 40 > n {
        return None;
    }
    // s[i] = XOR of s[i - j] for set bits j of c; as an offset into the window of l words: l - j.
    let taps: Vec<u16> = (1..=l).rev().filter(|&j| c[j / 64] >> (j % 64) & 1 == 1).map(|j| (l - j) as u16).collect();
    let init = (0..l).filter_map(|i| word(d, width, false, i)).collect();
    Some(Program::XorRecurrence { width, taps, init })
}

fn shift_left(v: &mut [u64], n: usize) {
    let (w, s) = (n / 64, n % 64);
    for i in (0..v.len()).rev() {
        let hi = if i >= w { v[i - w] << s } else { 0 };
        let lo = if s > 0 && i > w { v[i - w - 1] >> (64 - s) } else { 0 };
        v[i] = hi | lo;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(d: &[u8], what: &str) -> Program {
        let (p, n) = find(d).unwrap_or_else(|| panic!("{what}: nothing found"));
        assert_eq!(n, d.len(), "{what}: {p:?}");
        let mut code = Vec::new();
        p.encode(&mut code);
        let q = Program::decode(&mut Reader::new(&code)).unwrap();
        assert_eq!(p, q);
        let mut out = Vec::new();
        let mut g = Generator::new(q);
        for n in [1, 7, 64, d.len() - 72] {
            g.fill(n, &mut out);
        }
        assert_eq!(out, d, "{what}");
        assert!(code.len() < 1024, "{what}: {} bytes", code.len());
        p
    }

    fn words<const W: usize>(n: usize, mut f: impl FnMut(u64) -> [u8; W]) -> Vec<u8> {
        (0..n as u64).flat_map(&mut f).collect()
    }

    #[test]
    fn known_families_are_recovered_exactly() {
        check(&[0; 5000], "zeros");
        check(&b"abcdefg".repeat(900), "period 7");
        check(&words(2000, |i| (i as u32 * 12 + 5).to_be_bytes()), "arithmetic, big endian");
        check(&words(2000, |i| (i as u16).wrapping_mul(i as u16).to_le_bytes()), "squares");
        check(&words(2000, |i| (i * i * i * 7 + 3).to_le_bytes()), "cubic");
        let mut x = 3u32;
        check(
            &words(2000, |_| {
                x = x.wrapping_mul(5);
                x.to_le_bytes()
            }),
            "geometric",
        );
        let mut x = 1u64;
        let p = check(
            &words(2000, |_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(11);
                x.to_le_bytes()
            }),
            "LCG",
        );
        assert!(matches!(p, Program::Affine { .. }));
        let mut s = 99u64;
        let p = check(
            &words(2000, |_| {
                s = s.wrapping_add(0x9e3779b97f4a7c15);
                splitmix(s).to_le_bytes()
            }),
            "SplitMix",
        );
        assert!(matches!(p, Program::SplitMix { .. }));
        let record = words(900, |i| {
            let mut r = [0u8; 14];
            r[..4].copy_from_slice(&(i as u32).to_le_bytes());
            r[4..12].copy_from_slice(&(1_700_000_000 + i * 60).to_be_bytes());
            r[12] = 9;
            r[13] = i as u8;
            r
        });
        check(&record, "records");
    }

    #[test]
    fn xorshift_family_is_found_without_naming_it() {
        let mut x = 0x1234_5678_9abc_def1u64;
        let d = words(6000, |_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x.to_le_bytes()
        });
        assert!(matches!(check(&d, "xorshift64"), Program::XorRecurrence { width: 8, .. }));
        let mut y = 2463534242u32;
        let d = words(6000, |_| {
            y ^= y << 13;
            y ^= y >> 17;
            y ^= y << 5;
            y.to_le_bytes()
        });
        check(&d, "xorshift32");
    }

    #[test]
    fn noise_is_left_alone_and_partial_matches_stop_in_time() {
        let noise: Vec<u8> = (0..600u64).flat_map(|i| splitmix(i * i + 5).to_le_bytes()).collect();
        assert!(find(&noise).is_none());
        let mut d = b"xyz".repeat(1000);
        d[2500] ^= 1;
        assert_eq!(find(&d).unwrap().1, 2500);
    }
}
