//! Static order-0 rANS with 12-bit frequencies and 32-bit state, written backwards.

use repacore_core::bytes::{Reader, put_uv};
use repacore_core::{Error, Result, corrupt};

const BITS: u32 = 12;
const TOTAL: u32 = 1 << BITS;
const LOW: u32 = 1 << 23;

fn normalise(d: &[u8]) -> [u32; 256] {
    let mut n = [0u64; 256];
    d.iter().for_each(|&b| n[b as usize] += 1);
    let mut f = [0u32; 256];
    for s in 0..256 {
        if n[s] > 0 {
            f[s] = ((n[s] * u64::from(TOTAL) / d.len() as u64) as u32).max(1);
        }
    }
    // Give or take the rounding error where it changes the code lengths least.
    let mut sum: u32 = f.iter().sum();
    while sum != TOTAL && sum > 0 {
        let s = (0..256).max_by_key(|&s| f[s]).unwrap_or(0);
        if sum > TOTAL {
            let cut = (sum - TOTAL).min(f[s] / 2).max(1);
            f[s] -= cut;
            sum -= cut;
        } else {
            f[s] += TOTAL - sum;
            sum = TOTAL;
        }
    }
    f
}

pub fn encode(d: &[u8]) -> Vec<u8> {
    let f = normalise(d);
    let mut cum = [0u32; 257];
    let mut out = Vec::new();
    for s in 0..256 {
        cum[s + 1] = cum[s] + f[s];
        put_uv(&mut out, u64::from(f[s]));
    }
    let mut x = LOW;
    let mut tail = Vec::with_capacity(d.len());
    for &b in d.iter().rev() {
        let (fr, c) = (f[b as usize], cum[b as usize]);
        while x >= (LOW >> BITS << 8) * fr {
            tail.push(x as u8);
            x >>= 8;
        }
        x = ((x / fr) << BITS) + x % fr + c;
    }
    out.extend_from_slice(&x.to_le_bytes());
    out.extend(tail.iter().rev());
    out
}

pub fn decode(d: &[u8], n: usize) -> Result<Vec<u8>> {
    let mut r = Reader::new(d);
    let mut slot = Vec::with_capacity(TOTAL as usize);
    let mut table = [(0u32, 0u32); 256];
    for (s, t) in table.iter_mut().enumerate() {
        let f = r.uv()?;
        if f > u64::from(TOTAL) - slot.len() as u64 {
            return corrupt("rANS frequencies");
        }
        *t = (f as u32, slot.len() as u32);
        slot.resize(slot.len() + f as usize, s as u8);
    }
    let mut x = u32::from_le_bytes(r.array()?);
    if n > 0 && slot.len() != TOTAL as usize {
        return corrupt("rANS frequencies");
    }
    let rest = r.take(r.remaining())?;
    let mut bytes = rest.iter();
    let mut out = Vec::with_capacity(n.min(1 << 24));
    for _ in 0..n {
        let s = slot[(x & (TOTAL - 1)) as usize];
        let (f, c) = table[s as usize];
        x = f * (x >> BITS) + (x & (TOTAL - 1)) - c;
        while x < LOW {
            x = x << 8 | u32::from(*bytes.next().ok_or_else(|| Error::Truncated("rANS stream".into()))?);
        }
        out.push(s);
    }
    if x != LOW || bytes.next().is_some() {
        return corrupt("rANS final state");
    }
    Ok(out)
}
