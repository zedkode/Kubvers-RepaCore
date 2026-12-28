//! Differences against a similar block: sparse XOR, dense byte difference, or copy and insert.

use repacore_core::bytes::{Reader, put_uv};
use repacore_core::key::hash64;
use repacore_core::{Result, corrupt};
use std::collections::HashMap;

/// The shortest of the three encodings of `target` given `base`.
pub fn encode(base: &[u8], target: &[u8]) -> Vec<u8> {
    let mut best = copy_insert(base, target);
    if base.len() == target.len() {
        for c in [Some(sparse(base, target)), dense(base, target)].into_iter().flatten() {
            if c.len() < best.len() {
                best = c;
            }
        }
    }
    best
}

pub fn decode(base: &[u8], d: &[u8], len: usize) -> Result<Vec<u8>> {
    let mut r = Reader::new(d);
    let mut out;
    match r.u8()? {
        kind @ (0 | 1) => {
            if base.len() != len {
                return corrupt("delta between blocks of different length");
            }
            out = base.to_vec();
            let mut at = 0usize;
            while r.remaining() > 0 {
                let (gap, n) = (r.uv_usize()?, r.uv_usize()?);
                at = at
                    .checked_add(gap)
                    .filter(|&a| a <= len && n <= len - a)
                    .map_or_else(|| corrupt("delta position"), Ok)?;
                if kind == 0 {
                    for (o, x) in out[at..at + n].iter_mut().zip(r.take(n)?) {
                        *o ^= x;
                    }
                } else {
                    let add = r.u8()?;
                    out[at..at + n].iter_mut().for_each(|o| *o = o.wrapping_add(add));
                }
                at += n;
            }
        }
        2 => {
            out = Vec::with_capacity(len.min(1 << 24));
            while r.remaining() > 0 {
                let h = r.uv_usize()?;
                let n = h / 2;
                if n > len - out.len() {
                    return corrupt("delta longer than the block");
                }
                if h & 1 == 1 {
                    let from = r.uv_usize()?;
                    match from.checked_add(n).and_then(|e| base.get(from..e)) {
                        Some(s) => out.extend_from_slice(s),
                        None => return corrupt("delta copy outside the base"),
                    }
                } else {
                    out.extend_from_slice(r.take(n)?);
                }
            }
        }
        _ => return corrupt("delta kind"),
    }
    if out.len() == len { Ok(out) } else { corrupt("delta length") }
}

/// Changed stretches as XOR values; stretches closer than 3 bytes are merged.
fn sparse(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut o = vec![0];
    let (mut i, mut done) = (0, 0);
    while i < b.len() {
        if a[i] == b[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut stop = i + 1;
        i = stop;
        while i < b.len() && i - stop < 3 {
            i += 1;
            if a[i - 1] != b[i - 1] {
                stop = i;
            }
        }
        put_uv(&mut o, (start - done) as u64);
        put_uv(&mut o, (stop - start) as u64);
        o.extend((start..stop).map(|k| a[k] ^ b[k]));
        done = stop;
        i = stop;
    }
    o
}

/// Stretches that differ by one constant, the block form of "2 = 1 - 20"; `None` once it is
/// longer than the block itself.
fn dense(a: &[u8], b: &[u8]) -> Option<Vec<u8>> {
    let mut o = vec![1];
    let (mut i, mut done) = (0, 0);
    while i < b.len() {
        let add = b[i].wrapping_sub(a[i]);
        let n = (i..b.len()).take_while(|&k| b[k].wrapping_sub(a[k]) == add).count();
        if add != 0 {
            put_uv(&mut o, (i - done) as u64);
            put_uv(&mut o, n as u64);
            o.push(add);
            done = i + n;
        }
        i += n;
        if o.len() > b.len() + 1 {
            return None;
        }
    }
    Some(o)
}

fn copy_insert(a: &[u8], b: &[u8]) -> Vec<u8> {
    const GRAM: usize = 16;
    let mut index: HashMap<u64, usize> = HashMap::new();
    for i in (0..a.len().saturating_sub(GRAM - 1)).step_by(4) {
        index.entry(hash64(&a[i..i + GRAM])).or_insert(i);
    }
    let mut o = vec![2];
    let (mut i, mut lit) = (0, 0);
    let flush = |o: &mut Vec<u8>, from: usize, to: usize| {
        if to > from {
            put_uv(o, (to - from) as u64 * 2);
            o.extend_from_slice(&b[from..to]);
        }
    };
    while i + GRAM <= b.len() {
        if let Some(&s) = index.get(&hash64(&b[i..i + GRAM]))
            && a[s..s + GRAM] == b[i..i + GRAM]
        {
            let back = (0..(i - lit).min(s)).take_while(|&k| a[s - 1 - k] == b[i - 1 - k]).count();
            let ahead = a[s..].iter().zip(&b[i..]).take_while(|(x, y)| x == y).count();
            flush(&mut o, lit, i - back);
            put_uv(&mut o, (back + ahead) as u64 * 2 + 1);
            put_uv(&mut o, (s - back) as u64);
            i += ahead;
            lit = i;
        } else {
            i += 1;
        }
    }
    flush(&mut o, lit, b.len());
    o
}

/// Two super-features: blocks that share most of their content tend to share at least one.
pub fn sketch(d: &[u8]) -> [u64; 2] {
    let mut best = [0u64; 4];
    let mut h = 0u64;
    for (i, &b) in d.iter().enumerate() {
        h = (h << 1).wrapping_add(gear(b));
        if i >= 31 && h >> 61 == 0 {
            for (k, m) in best.iter_mut().enumerate() {
                let v =
                    h.wrapping_mul(0x9e37_79b9_7f4a_7c15u64.wrapping_add(k as u64 * 0x1234_5678_9abc_def2)) ^ h >> 31;
                *m = (*m).max(v);
            }
        }
    }
    [best[0].rotate_left(7) ^ best[1], best[2].rotate_left(7) ^ best[3]]
}

/// Random value per byte for rolling (gear) hashes.
pub const fn gear(b: u8) -> u64 {
    let mut z = (b as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn noise(n: usize) -> Vec<u8> {
        (0..n).map(|i| gear(i as u8).rotate_left(i as u32 / 256 * 5) as u8).collect()
    }

    #[test]
    fn small_edits_cost_little_and_are_found_by_sketch() {
        let a = noise(8192);
        let mut b = a.clone();
        b[4000] ^= 5;
        b[7000..7004].fill(1);
        assert!(encode(&a, &b).len() < 24);
        let shifted = [b"insert".as_slice(), &a].concat();
        assert!(encode(&a, &shifted).len() < 24);
        let brighter: Vec<u8> = a.iter().map(|v| v.wrapping_add(236)).collect();
        assert!(encode(&a, &brighter).len() < 8);
        assert!(sketch(&a).iter().zip(sketch(&b)).any(|(x, y)| *x == y));
        for t in [b, shifted, brighter] {
            assert_eq!(decode(&a, &encode(&a, &t), t.len()).unwrap(), t);
        }
    }

    /// Regression: an abandoned dense encoding used to win over a literal longer than 63 bytes.
    #[test]
    fn unrelated_blocks_stay_exact() {
        let (a, b) = (vec![0; 200], noise(200));
        assert_eq!(decode(&a, &encode(&a, &b), 200).unwrap(), b);
    }

    proptest! {
        #[test]
        fn exact_for_any_pair(a in prop::collection::vec(0u8..4, 0..300), b in prop::collection::vec(0u8..4, 0..300)) {
            prop_assert_eq!(decode(&a, &encode(&a, &b), b.len()).unwrap(), b.clone());
            let n = a.len().min(b.len());
            prop_assert_eq!(decode(&a[..n], &encode(&a[..n], &b[..n]), n).unwrap(), b[..n].to_vec());
        }

        #[test]
        fn garbage_never_panics(a in prop::collection::vec(any::<u8>(), 0..50), d in prop::collection::vec(any::<u8>(), 0..80), n in 0usize..100) {
            let _ = decode(&a, &d, n);
        }
    }
}
