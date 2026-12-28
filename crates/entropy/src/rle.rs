//! Run-length coding: a varint header `len * 2 + is_run`, then one byte or `len` literal bytes.

use repacore_core::bytes::{Reader, put_uv};
use repacore_core::{Result, corrupt};

pub fn encode(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut lit, mut i) = (0, 0);
    while i < d.len() {
        let n = d[i..].iter().take_while(|&&b| b == d[i]).count();
        if n >= 4 || i + n == d.len() {
            let keep_literal = n < 4;
            let stop = if keep_literal { i + n } else { i };
            if stop > lit {
                put_uv(&mut out, (stop - lit) as u64 * 2);
                out.extend_from_slice(&d[lit..stop]);
            }
            if !keep_literal {
                put_uv(&mut out, n as u64 * 2 + 1);
                out.push(d[i]);
            }
            lit = i + n;
        }
        i += n;
    }
    out
}

pub fn decode(d: &[u8], len: usize) -> Result<Vec<u8>> {
    let mut r = Reader::new(d);
    let mut out = Vec::new();
    while r.remaining() > 0 {
        let h = r.uv_usize()?;
        if h / 2 > len - out.len() {
            return corrupt("run longer than the output");
        }
        if h & 1 == 1 {
            let b = r.u8()?;
            out.resize(out.len() + h / 2, b);
        } else {
            out.extend_from_slice(r.take(h / 2)?);
        }
    }
    Ok(out)
}
