//! Canonical Huffman, order 0, code lengths up to 15 stored as 4-bit values.

use repacore_core::bits::{BitReader, BitWriter};
use repacore_core::{Error, Result, corrupt};

const MAX: usize = 15;

fn lengths(freq: &[u64; 256]) -> [u8; 256] {
    let mut f = *freq;
    loop {
        // Two-queue construction over sorted leaves.
        let mut leaves: Vec<(u64, usize)> = (0..256).filter(|&s| f[s] > 0).map(|s| (f[s], s)).collect();
        leaves.sort_unstable();
        let mut len = [0u8; 256];
        if leaves.len() < 2 {
            leaves.iter().for_each(|l| len[l.1] = 1);
            return len;
        }
        let n = leaves.len();
        let mut weight: Vec<u64> = leaves.iter().map(|l| l.0).collect();
        let mut parent = vec![0usize; 2 * n - 1];
        let (mut a, mut b) = (0, n);
        for _ in 0..n - 1 {
            let mut take = || {
                if a < n && (b >= weight.len() || weight[a] <= weight[b]) {
                    a += 1;
                    a - 1
                } else {
                    b += 1;
                    b - 1
                }
            };
            let (x, y) = (take(), take());
            let id = weight.len();
            weight.push(weight[x] + weight[y]);
            parent[x] = id;
            parent[y] = id;
        }
        let mut depth = vec![0usize; 2 * n - 1];
        for i in (0..2 * n - 2).rev() {
            depth[i] = depth[parent[i]] + 1;
        }
        if depth[..n].iter().all(|&d| d <= MAX) {
            leaves.iter().enumerate().for_each(|(i, l)| len[l.1] = depth[i] as u8);
            return len;
        }
        // Flatten the distribution until the deepest code fits.
        f.iter_mut().filter(|v| **v > 0).for_each(|v| *v = *v / 2 + 1);
    }
}

fn codes(len: &[u8; 256]) -> [u16; 256] {
    let mut out = [0; 256];
    let mut code = 0u32;
    for l in 1..=MAX as u8 {
        for s in 0..256 {
            if len[s] == l {
                out[s] = code as u16;
                code += 1;
            }
        }
        code <<= 1;
    }
    out
}

pub fn encode(d: &[u8]) -> Vec<u8> {
    let mut f = [0u64; 256];
    d.iter().for_each(|&b| f[b as usize] += 1);
    let len = lengths(&f);
    let code = codes(&len);
    let mut w = BitWriter::default();
    len.iter().for_each(|&l| w.put(u64::from(l), 4));
    d.iter().for_each(|&b| w.put(u64::from(code[b as usize]), u32::from(len[b as usize])));
    w.finish()
}

pub fn decode(d: &[u8], n: usize) -> Result<Vec<u8>> {
    let mut r = BitReader::new(d);
    let mut len = [0u8; 256];
    for l in &mut len {
        *l = r.get(4)? as u8;
    }
    let mut table = vec![(0u8, 0u8); 1 << MAX];
    let code = codes(&len);
    let mut used = 0usize;
    for s in 0..256 {
        if len[s] > 0 {
            let span = 1 << (MAX - len[s] as usize);
            let start = (code[s] as usize) << (MAX - len[s] as usize);
            used += span;
            if used > 1 << MAX || start + span > 1 << MAX {
                return corrupt("Huffman code lengths");
            }
            table[start..start + span].fill((s as u8, len[s]));
        }
    }
    if n as u64 > d.len() as u64 * 8 {
        return Err(Error::Truncated("Huffman stream".into()));
    }
    let bits = d.len() as u64 * 8;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let have = (bits - r.bit_pos()).min(MAX as u64) as u32;
        let peek = (r.peek(have) << (MAX as u32 - have)) as usize;
        let (s, l) = table[peek];
        if l == 0 || u32::from(l) > have {
            return corrupt("Huffman code");
        }
        r.skip(u64::from(l));
        out.push(s);
    }
    Ok(out)
}
