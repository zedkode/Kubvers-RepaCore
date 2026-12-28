//! Experiment: which parts of the analysis would a graphics processor speed up?
//!
//! Two kernels of opposite character, each with a processor twin that returns the same numbers:
//! block hashing reads every byte once, so the transfer dominates; the period search compares a
//! block with itself at thousands of distances, so the computation dominates.

#[cfg(feature = "wgpu")]
mod device;
#[cfg(feature = "wgpu")]
pub use device::{Gpu, Times};

use repacore_core::pool;

/// Bytes per hashed block.
pub const HASHED: usize = 4 << 10;
/// Bytes per block of the period search.
pub const SEARCHED: usize = 64 << 10;
/// Distances tried: 1 to this.
pub const LAGS: usize = 4096;

pub fn hash_block(d: &[u8]) -> [u32; 2] {
    let mut h = [0x9e37_79b9u32, 0x85eb_ca6b];
    for &w in d.as_chunks::<4>().0 {
        let w = u32::from_le_bytes(w);
        h[0] = (h[0] ^ w).wrapping_mul(0xcc9e_2d51);
        h[0] ^= h[0] >> 15;
        h[1] = (h[1] ^ w.rotate_left(16)).wrapping_mul(0x1b87_3593);
        h[1] ^= h[1] >> 13;
    }
    h
}

/// How many bytes equal the one `lag` before, from the first whole word that has such a byte.
pub fn matches(d: &[u8], lag: usize) -> u32 {
    let from = (lag / 4 + 1) * 4;
    let (a, b) = (&d[from..], &d[from - lag..]);
    // Short runs keep the sum in bytes, which the compiler turns into vector code.
    a.chunks(128)
        .zip(b.chunks(128))
        .map(|(a, b)| u32::from(a.iter().zip(b).map(|(x, y)| u8::from(x == y)).sum::<u8>()))
        .sum()
}

fn blocks<T: Send>(d: &[u8], size: usize, threads: usize, f: impl Fn(&[u8]) -> T + Sync) -> Vec<T> {
    // About ten jobs per thread: handing them out must cost little, and no thread may run dry.
    let each = (d.len() / size).div_ceil(threads * 10).max(1);
    let jobs: Vec<&[u8]> = d[..d.len() / size * size].chunks(size * each).collect();
    let mut out = Vec::new();
    let job = |i: usize| Ok::<_, std::convert::Infallible>(jobs[i].chunks(size).map(&f).collect::<Vec<T>>());
    let Ok(()) = pool::ordered(threads, jobs.len(), job, |_, v| {
        out.extend(v);
        Ok(())
    });
    out
}

pub fn hash_cpu(d: &[u8], threads: usize) -> Vec<u32> {
    blocks(d, HASHED, threads, hash_block).into_iter().flatten().collect()
}

/// For every block and every distance the number of matches.
pub fn search_cpu(d: &[u8], threads: usize) -> Vec<u32> {
    blocks(d, SEARCHED, threads, |b| (1..=LAGS).map(|l| matches(b, l)).collect::<Vec<_>>())
        .into_iter()
        .flatten()
        .collect()
}

/// The distance at which the most bytes repeat, with their number, given the result of a search.
/// The shortest one wins a tie, so a period beats its multiples.
pub fn best_period(counts: &[u32]) -> Option<(usize, u64)> {
    let mut sum = vec![0u64; LAGS];
    counts.chunks(LAGS).for_each(|b| sum.iter_mut().zip(b).for_each(|(s, &n)| *s += u64::from(n)));
    let best = (0..LAGS).max_by_key(|&l| (sum[l], LAGS - l))?;
    (sum[best] > 0).then_some((best + 1, sum[best]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_finds_the_period() {
        let d: Vec<u8> = (0..SEARCHED * 2).map(|i| ((i % 777) * 31 % 251) as u8).collect();
        let m = search_cpu(&d, 2);
        assert_eq!(m.len(), 2 * LAGS);
        assert_eq!(best_period(&m), Some((777, 2 * (SEARCHED as u64 - 780))));
        assert_eq!(best_period(&[]), None);
        assert_eq!(m[776] as usize, SEARCHED - 780);
        assert_eq!(hash_cpu(&d, 1), hash_cpu(&d, 3));
    }
}
