//! Input side: splits the data stream D into elementary values and blocks (memories 30 to 34).

use crate::{BLOCK, Params, SIDE};
use repacore_core::{Error, Result, corrupt};
use std::collections::{HashMap, HashSet};

/// Reads symbol `i` of `body`. Sub-byte symbols are taken most significant first.
pub fn symbol(body: &[u8], bits: u32, i: usize) -> u32 {
    match bits {
        8 => u32::from(body[i]),
        1 => u32::from(body[i / 8] >> (7 - i % 8) & 1),
        4 => u32::from(body[i / 2] >> (4 - i % 2 * 4) & 15),
        _ => {
            let n = bits as usize / 8;
            body[i * n..(i + 1) * n].iter().rev().fold(0, |v, &b| v << 8 | u32::from(b))
        }
    }
}

/// Appends symbols to `out`; the inverse of [`symbol`] for whole frames.
pub fn pack(symbols: &[u32], bits: u32, out: &mut Vec<u8>) {
    match bits {
        8 => out.extend(symbols.iter().map(|&s| s as u8)),
        1 => out.extend(symbols.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, &s)| b | (s as u8) << (7 - i)))),
        4 => out.extend(symbols.chunks(2).map(|c| (c[0] as u8) << 4 | c.get(1).map_or(0, |&s| s as u8))),
        _ => {
            let n = bits as usize / 8;
            for s in symbols {
                out.extend_from_slice(&s.to_le_bytes()[..n]);
            }
        }
    }
}

/// Memory 30. The full domain is implicit; an explicit table lists only the values that occur and
/// is used when shorter addresses pay for it.
pub enum Alphabet {
    Implicit { bits: u32 },
    Table { values: Vec<u32>, direct: Vec<u32>, map: HashMap<u32, u32> },
}

const MAX_TABLE: usize = 1 << 20;

impl Alphabet {
    pub fn scan(body: &[u8], bits: u32, n: u64) -> Self {
        let mut values: Vec<u32> = if bits <= 24 {
            let mut seen = vec![0u64; (1usize << bits).div_ceil(64)];
            for i in 0..n as usize {
                let s = symbol(body, bits, i) as usize;
                seen[s / 64] |= 1 << (s % 64);
            }
            (0..1u32 << bits).filter(|&v| seen[v as usize / 64] >> (v % 64) & 1 == 1).collect()
        } else {
            let mut seen = HashSet::new();
            for i in 0..n as usize {
                seen.insert(symbol(body, bits, i));
                if seen.len() > MAX_TABLE {
                    return Self::Implicit { bits };
                }
            }
            seen.into_iter().collect()
        };
        let w = repacore_core::bits::width(values.len() as u64);
        let gain = n * u64::from(bits.saturating_sub(w));
        if values.is_empty() || values.len() > MAX_TABLE || gain <= values.len() as u64 * u64::from(bits) {
            return Self::Implicit { bits };
        }
        values.sort_unstable();
        Self::from_values(values, bits)
    }

    pub fn from_values(values: Vec<u32>, bits: u32) -> Self {
        let (mut direct, mut map) = (Vec::new(), HashMap::new());
        if bits <= 16 {
            direct = vec![0; 1 << bits];
            for (i, &v) in values.iter().enumerate() {
                direct[v as usize] = i as u32;
            }
        } else {
            map = values.iter().enumerate().map(|(i, &v)| (v, i as u32)).collect();
        }
        Self::Table { values, direct, map }
    }

    /// Bits of an address in this memory.
    pub fn address_bits(&self) -> u32 {
        match self {
            Self::Implicit { bits } => *bits,
            Self::Table { values, .. } => repacore_core::bits::width(values.len() as u64),
        }
    }

    pub fn address(&self, v: u32) -> u32 {
        match self {
            Self::Implicit { .. } => v,
            Self::Table { direct, .. } if !direct.is_empty() => direct[v as usize],
            Self::Table { map, .. } => map[&v],
        }
    }

    pub fn value(&self, address: u32) -> Result<u32> {
        match self {
            Self::Implicit { .. } => Ok(address),
            Self::Table { values, .. } => match values.get(address as usize) {
                Some(&v) => Ok(v),
                None => corrupt("address outside the reference memory"),
            },
        }
    }
}

/// The symbol stream cut into frames of blocks.
pub struct Source<'a> {
    pub body: &'a [u8],
    pub p: &'a Params,
    /// Real symbols in `body`.
    pub symbols: u64,
}

impl Source<'_> {
    pub fn blocks(&self) -> u64 {
        match self.p.image {
            None => self.symbols.div_ceil(BLOCK as u64),
            Some(_) => self.symbols / self.p.frame_symbols() * self.p.frame_blocks() as u64,
        }
    }

    /// Loads block `n` as addresses in memory 30. Positions outside the data read as address 0;
    /// the known dimensions remove that padding again.
    pub fn load(&self, n: u64, alphabet: &Alphabet, out: &mut [u32; BLOCK]) {
        let bits = self.p.symbol_bits;
        out.fill(0);
        match self.p.image {
            None => {
                let start = n as usize * BLOCK;
                let len = BLOCK.min(self.symbols as usize - start);
                for (k, o) in out[..len].iter_mut().enumerate() {
                    *o = alphabet.address(symbol(self.body, bits, start + k));
                }
            }
            Some(img) => {
                let per_frame = self.p.frame_blocks() as u64;
                let (frame, inside) = (n / per_frame, (n % per_frame) as usize);
                let (w, h) = (img.width as usize, img.height as usize);
                let (bx, by) =
                    (inside % self.p.strip_blocks as usize * SIDE, inside / self.p.strip_blocks as usize * SIDE);
                let base = frame as usize * w * h;
                for y in 0..SIDE.min(h.saturating_sub(by)) {
                    for x in 0..SIDE.min(w.saturating_sub(bx)) {
                        let v = symbol(self.body, bits, base + (by + y) * w + bx + x);
                        out[y * SIDE + x] = alphabet.address(v);
                    }
                }
            }
        }
    }
}

/// Chooses the geometry from the content: uncompressed BMP pixels, PCM WAV samples, else bytes.
pub fn detect(data: &[u8]) -> Params {
    let u16_at = |i: usize| data.get(i..i + 2).map(|b| u32::from(u16::from_le_bytes([b[0], b[1]])));
    let u32_at = |i: usize| data.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if data.starts_with(b"BM")
        && let (Some(off), Some(w), Some(h), Some(bpp), Some(0)) =
            (u32_at(10), u32_at(18), u32_at(22), u16_at(28), u32_at(30))
    {
        let h = (h as i32).unsigned_abs();
        let p = Params::image(w, h, bpp, None, u64::from(off));
        let exact = matches!(bpp, 24 | 32) && (u64::from(w) * u64::from(bpp / 8)).is_multiple_of(4);
        if exact && p.validate().is_ok() && u64::from(off) + p.frame_symbols() * u64::from(bpp / 8) <= data.len() as u64
        {
            return p;
        }
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") && u16_at(20) == Some(1) {
        let bits = u16_at(34).unwrap_or(8);
        if matches!(bits, 16 | 24 | 32) {
            return Params { symbol_bits: bits, ..Params::default() };
        }
    }
    Params::default()
}

/// Prologue, body, epilogue, and the number of symbols in the body.
type Split<'a> = (&'a [u8], &'a [u8], &'a [u8], u64);

/// Splits the input into prologue, body made of whole symbols (whole frames for images), epilogue.
pub fn split<'a>(data: &'a [u8], p: &Params) -> Result<Split<'a>> {
    let header = p.image.map_or(0, |i| i.header);
    if header > data.len() as u64 {
        return Err(Error::Unsupported("image header is longer than the file".into()));
    }
    let (pro, rest) = data.split_at(header as usize);
    let mut symbols = rest.len() as u64 * 8 / u64::from(p.symbol_bits);
    if p.image.is_some() {
        symbols -= symbols % p.frame_symbols();
    }
    let (body, epi) = rest.split_at((symbols * u64::from(p.symbol_bits) / 8) as usize);
    Ok((pro, body, epi, symbols))
}
