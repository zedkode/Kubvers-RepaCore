//! Reversible byte-to-byte transforms: the output is the residual of a simple predictor.

use repacore_core::bytes::{Reader, put_uv};
use repacore_core::{Result, corrupt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    Identity,
    /// Subtracts the word `lag` bytes earlier, `order` times.
    Delta {
        lag: u32,
        width: u8,
        order: u8,
    },
    Xor {
        lag: u32,
    },
    /// Paeth prediction from left, up and up-left, for pixels of `bpp` bytes in rows of `row` bytes.
    Paeth {
        row: u32,
        bpp: u8,
    },
    /// Groups the k-th bytes of all `width`-byte words.
    BytePlanes {
        width: u8,
    },
    /// Groups the k-th bits of all bytes, in blocks of 8.
    BitPlanes,
}

fn get(d: &[u8], i: usize, w: usize) -> u64 {
    d[i..i + w].iter().rev().fold(0, |v, &b| v << 8 | u64::from(b))
}

fn put(d: &mut [u8], i: usize, w: usize, v: u64) {
    d[i..i + w].copy_from_slice(&v.to_le_bytes()[..w]);
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (x, y, z) = (i32::from(a), i32::from(b), i32::from(c));
    let p = x + y - z;
    let (pa, pb, pc) = ((p - x).abs(), (p - y).abs(), (p - z).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

impl Transform {
    pub fn apply(self, d: &[u8]) -> Vec<u8> {
        let mut o = d.to_vec();
        match self {
            Self::Identity => {}
            Self::Delta { lag, width, order } => {
                let (lag, w) = (lag as usize, width as usize);
                for _ in 0..order {
                    let src = o.clone();
                    for i in (lag..(o.len() / w * w).saturating_sub(w - 1)).step_by(w) {
                        put(&mut o, i, w, get(&src, i, w).wrapping_sub(get(&src, i - lag, w)));
                    }
                }
            }
            Self::Xor { lag } => (lag as usize..d.len()).for_each(|i| o[i] = d[i] ^ d[i - lag as usize]),
            Self::Paeth { row, bpp } => {
                let (row, bpp) = (row as usize, bpp as usize);
                for i in 0..d.len() {
                    o[i] = d[i].wrapping_sub(Self::predict(d, i, row, bpp));
                }
            }
            Self::BytePlanes { width } => {
                let (w, n) = (width as usize, d.len() / width as usize);
                for i in 0..n {
                    for k in 0..w {
                        o[k * n + i] = d[i * w + k];
                    }
                }
            }
            Self::BitPlanes => {
                for (o, c) in o.as_chunks_mut::<8>().0.iter_mut().zip(d.as_chunks::<8>().0) {
                    o.copy_from_slice(&transpose(get(c, 0, 8)).to_le_bytes());
                }
            }
        }
        o
    }

    pub fn invert(self, mut d: Vec<u8>) -> Vec<u8> {
        match self {
            Self::Identity => {}
            Self::Delta { lag, width, order } => {
                let (lag, w) = (lag as usize, width as usize);
                for _ in 0..order {
                    for i in (lag..(d.len() / w * w).saturating_sub(w - 1)).step_by(w) {
                        let v = get(&d, i, w).wrapping_add(get(&d, i - lag, w));
                        put(&mut d, i, w, v);
                    }
                }
            }
            Self::Xor { lag } => (lag as usize..d.len()).for_each(|i| d[i] ^= d[i - lag as usize]),
            Self::Paeth { row, bpp } => {
                for i in 0..d.len() {
                    d[i] = d[i].wrapping_add(Self::predict(&d, i, row as usize, bpp as usize));
                }
            }
            Self::BytePlanes { width } => {
                let (w, n) = (width as usize, d.len() / width as usize);
                let src = d.clone();
                for i in 0..n {
                    for k in 0..w {
                        d[i * w + k] = src[k * n + i];
                    }
                }
            }
            Self::BitPlanes => {
                for c in d.as_chunks_mut::<8>().0 {
                    let v = transpose(get(c, 0, 8));
                    c.copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        d
    }

    fn predict(d: &[u8], i: usize, row: usize, bpp: usize) -> u8 {
        let at = |back: usize| if i >= back { d[i - back] } else { 0 };
        paeth(at(bpp), at(row), at(row + bpp))
    }

    pub fn encode(self, o: &mut Vec<u8>) {
        match self {
            Self::Identity => o.push(0),
            Self::Delta { lag, width, order } => {
                o.extend([1, width, order]);
                put_uv(o, u64::from(lag));
            }
            Self::Xor { lag } => {
                o.push(2);
                put_uv(o, u64::from(lag));
            }
            Self::Paeth { row, bpp } => {
                o.extend([3, bpp]);
                put_uv(o, u64::from(row));
            }
            Self::BytePlanes { width } => o.extend([4, width]),
            Self::BitPlanes => o.push(5),
        }
    }

    pub fn decode(r: &mut Reader) -> Result<Self> {
        let lag = |r: &mut Reader| match u32::try_from(r.uv()?) {
            Ok(v @ 1..) => Ok(v),
            _ => corrupt("transform distance"),
        };
        let t = match r.u8()? {
            0 => Self::Identity,
            1 => Self::Delta { width: r.u8()?, order: r.u8()?, lag: lag(r)? },
            2 => Self::Xor { lag: lag(r)? },
            3 => Self::Paeth { bpp: r.u8()?, row: lag(r)? },
            4 => Self::BytePlanes { width: r.u8()? },
            5 => Self::BitPlanes,
            _ => return corrupt("unknown transform"),
        };
        let fine = match t {
            Self::Delta { lag, width, order } => {
                matches!(width, 1 | 2 | 4 | 8) && order <= 4 && lag.is_multiple_of(u32::from(width))
            }
            Self::Paeth { bpp, .. } => (1..=16).contains(&bpp),
            Self::BytePlanes { width } => (2..=16).contains(&width),
            _ => true,
        };
        if fine { Ok(t) } else { corrupt("transform parameters") }
    }

    /// Plausible transforms for `d`, most promising first, judged by order-0 cost on a sample.
    pub fn candidates(d: &[u8], keep: usize) -> Vec<Self> {
        let sample = &d[d.len() / 3..][..d.len().min(1 << 17).min(d.len() - d.len() / 3)];
        if sample.len() < 64 {
            return Vec::new();
        }
        let mut list = vec![Self::BitPlanes];
        for width in [2u8, 3, 4, 8] {
            list.push(Self::BytePlanes { width });
        }
        for (lag, width) in [(1, 1), (2, 1), (3, 1), (4, 1), (2, 2), (4, 2), (4, 4), (8, 4), (8, 8), (6, 1), (16, 4)] {
            list.push(Self::Delta { lag, width, order: 1 });
            list.push(Self::Delta { lag, width, order: 2 });
        }
        if let Some(row) = best_lag(d) {
            list.push(Self::Delta { lag: row, width: 1, order: 1 });
            list.push(Self::Xor { lag: row });
            for bpp in [1, 2, 3, 4] {
                list.push(Self::Paeth { row, bpp });
            }
        }
        let mut scored: Vec<(u64, Self)> = list.into_iter().map(|t| (cost(&t.apply(sample)), t)).collect();
        scored.sort_by_key(|s| s.0);
        let plain = cost(sample);
        scored.into_iter().filter(|s| s.0 < plain - plain / 50).take(keep).map(|s| s.1).collect()
    }
}

fn transpose(mut x: u64) -> u64 {
    let mut t = (x ^ x >> 7) & 0x00aa_00aa_00aa_00aa;
    x ^= t ^ t << 7;
    t = (x ^ x >> 14) & 0x0000_cccc_0000_cccc;
    x ^= t ^ t << 14;
    t = (x ^ x >> 28) & 0x0000_0000_f0f0_f0f0;
    x ^ t ^ t << 28
}

/// Order-0 cost in bits with the position modulo 4 as context, which separates byte planes.
fn cost(d: &[u8]) -> u64 {
    let mut n = [[0u32; 256]; 4];
    d.iter().enumerate().for_each(|(i, &b)| n[i & 3][b as usize] += 1);
    let mut bits = 0.0;
    for h in &n {
        let t = f64::from(h.iter().sum::<u32>());
        bits += h.iter().filter(|&&c| c > 0).map(|&c| f64::from(c) * (t / f64::from(c)).log2()).sum::<f64>();
    }
    bits as u64
}

/// The distance above 16 at which bytes resemble each other most, typically a row of pixels.
fn best_lag(d: &[u8]) -> Option<u32> {
    let n = 2048.min(d.len() / 4);
    let max = (d.len() / 2).min(1 << 14);
    if n < 512 || max < 32 {
        return None;
    }
    let base = d.len() - n;
    let score = |lag: usize| -> u64 { (base..d.len()).step_by(3).map(|i| u64::from(d[i].abs_diff(d[i - lag]))).sum() };
    let (best, lag) = (17..max.min(base)).map(|l| (score(l), l)).min()?;
    let mean = (17..200.min(max)).map(score).sum::<u64>() / (200.min(max) as u64 - 17).max(1);
    (best < mean / 2).then_some(lag as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn every_transform_is_reversible(d in prop::collection::vec(any::<u8>(), 0..700), lag in 1u32..90) {
            let mut all = vec![Transform::Identity, Transform::BitPlanes, Transform::Xor { lag }];
            for width in [1u8, 2, 4, 8] {
                for order in 1..=3 {
                    all.push(Transform::Delta { lag: lag * u32::from(width), width, order });
                }
                all.push(Transform::Paeth { row: lag, bpp: width });
                all.push(Transform::BytePlanes { width: width + 1 });
            }
            for t in all {
                let mut code = Vec::new();
                t.encode(&mut code);
                prop_assert_eq!(Transform::decode(&mut Reader::new(&code)).unwrap(), t);
                prop_assert_eq!(t.invert(t.apply(&d)), d.clone(), "{:?}", t);
            }
        }
    }

    #[test]
    fn gradients_call_for_prediction() {
        let d: Vec<u8> = (0..60_000usize).map(|i| (i % 300 + i / 300 * 2) as u8).collect();
        assert!(!Transform::candidates(&d, 2).is_empty());
    }
}
