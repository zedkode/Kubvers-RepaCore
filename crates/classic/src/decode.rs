//! Key processor 44: rebuilds the data stream D' from the program code and the stored definitions.

use crate::source::{Alphabet, pack};
use crate::{BLOCK, FLAG_OFFSET_FRAMES, Image, Params, SIDE, tag};
use repacore_core::bits::{BitReader, width};
use repacore_core::bytes::Reader;
use repacore_core::krc::Archive;
use repacore_core::{Error, Limits, Result, corrupt, io};
use std::io::Write;

/// Everything in the archive except the block contents.
struct Program<'a> {
    p: Params,
    symbols: u64,
    alphabet: Alphabet,
    block_data: Vec<&'a [u8]>,
    /// Section number (upper 24 bits) and bit position (lower 40) of every block.
    block_at: Vec<u64>,
    strips: Seqs,
    frames: Seqs,
    prologue: &'a [u8],
    epilogue: &'a [u8],
}

struct Seqs {
    flat: Vec<u32>,
    each: usize,
}

impl Seqs {
    /// Reads `count` sequences of `each` references; only the last one may be shorter.
    fn read(data: &[u8], count: u64, each: usize, last: usize, known: u64, lim: &Limits, what: &str) -> Result<Self> {
        let refs = match count {
            0 => 0,
            c => (c - 1).saturating_mul(each as u64).saturating_add(last as u64),
        };
        if refs > data.len() as u64 * 8 {
            return Err(Error::Truncated(what.into()));
        }
        let mut flat = Vec::with_capacity(lim.alloc(refs * 4, what)? / 4);
        let mut r = BitReader::new(data);
        let mut seen = 0u64;
        for _ in 0..refs {
            let id = get_ref(&mut r, &mut seen, what)?;
            flat.push(id);
        }
        if seen != known {
            return corrupt(format!("{what}: {seen} of {known} definitions are referenced"));
        }
        Ok(Self { flat, each })
    }

    fn get(&self, id: u32) -> &[u32] {
        let start = (id as usize * self.each).min(self.flat.len());
        &self.flat[start..(start + self.each).min(self.flat.len())]
    }
}

fn get_ref(r: &mut BitReader, seen: &mut u64, what: &str) -> Result<u32> {
    if !r.bit()? {
        *seen += 1;
        return u32::try_from(*seen - 1).map_err(|_| Error::Limit(what.into()));
    }
    let id = r.get(width(*seen))?;
    if id >= *seen {
        return corrupt(format!("{what}: reference {id} to something not defined yet"));
    }
    Ok(id as u32)
}

impl<'a> Program<'a> {
    fn parse(a: &Archive<'a>, lim: &Limits) -> Result<Self> {
        let mut r = Reader::new(a.one(tag::PARAMS)?);
        let mut v = [0u64; 10];
        for x in &mut v {
            *x = r.uv()?;
        }
        r.finish()?;
        let small = |x: u64| u32::try_from(x).map_err(|_| Error::Corrupt("parameter out of range".into()));
        let optional = |t: u8| if a.all(t).next().is_some() { a.one(t) } else { Ok(&[][..]) };
        let (prologue, epilogue) = (optional(tag::PROLOGUE)?, optional(tag::EPILOGUE)?);
        let image = (v[3] != 0 || v[4] != 0)
            .then(|| Ok::<_, Error>(Image { width: small(v[3])?, height: small(v[4])?, header: prologue.len() as u64 }))
            .transpose()?;
        let p = Params {
            symbol_bits: small(v[0])?,
            strip_blocks: small(v[1])?,
            frame_strips: small(v[2])?,
            image,
            offset_frames: a.header.flags & FLAG_OFFSET_FRAMES != 0,
            max_index: 0,
        };
        p.validate()?;
        let (symbols, n_blocks, n_strips, n_frames, n_values) = (v[5], v[6], v[7], v[8], v[9]);
        let body_bits = symbols.checked_mul(u64::from(p.symbol_bits)).filter(|b| b % 8 == 0);
        let size = body_bits.map(|b| b / 8 + (prologue.len() + epilogue.len()) as u64);
        if size != Some(a.header.original_size) {
            return corrupt("sizes in the parameters do not add up to the original size");
        }
        if image.is_some() && !symbols.is_multiple_of(p.frame_symbols()) {
            return corrupt("partial image frame");
        }

        let alphabet = if n_values > 0 {
            let table = a.one(tag::ALPHABET)?;
            if n_values > 1 << 20 || n_values * u64::from(p.symbol_bits) > table.len() as u64 * 8 {
                return corrupt("reference memory table");
            }
            let mut b = BitReader::new(table);
            let values = (0..n_values).map(|_| Ok(b.get(p.symbol_bits)? as u32)).collect::<Result<Vec<_>>>()?;
            Alphabet::Table { values, direct: Vec::new(), map: Default::default() }
        } else {
            Alphabet::Implicit { bits: p.symbol_bits }
        };

        let block_data = a.all(tag::BLOCKS).map(|s| s.checked()).collect::<Result<Vec<_>>>()?;
        let bytes: u64 = block_data.iter().map(|d| d.len() as u64).sum();
        if n_blocks > bytes * 8 {
            return corrupt("more blocks than block data");
        }
        let mut block_at = Vec::with_capacity(lim.alloc(n_blocks * 8, "block table")? / 8);
        let bits = alphabet.address_bits();
        'sections: for (s, data) in block_data.iter().enumerate() {
            let len = data.len() as u64 * 8;
            let mut at = 0;
            // At least one flag bit per block; the last partial byte holds only padding.
            while block_at.len() < n_blocks as usize {
                let need = block_len(data, at, bits)?;
                if at + need > len {
                    return Err(Error::Truncated("block definition".into()));
                }
                block_at.push((s as u64) << 40 | at);
                at += need;
                if len - at < 8 && s + 1 < block_data.len() {
                    continue 'sections;
                }
            }
        }
        if block_at.len() as u64 != n_blocks {
            return Err(Error::Truncated("block definitions".into()));
        }

        // Only the final strip of a one-dimensional stream can be short.
        let total = match image {
            None => symbols.div_ceil(BLOCK as u64),
            Some(_) => symbols / p.frame_symbols() * p.frame_blocks() as u64,
        };
        let part = |n: u64, each: u64| if n == 0 { 0 } else { ((n - 1) % each + 1) as usize };
        let last_strip = part(total, u64::from(p.strip_blocks));
        let last_frame = part(total.div_ceil(u64::from(p.strip_blocks)), u64::from(p.frame_strips));
        let strips = Seqs::read(
            &joined(a, tag::STRIPS)?,
            n_strips,
            p.strip_blocks as usize,
            last_strip,
            n_blocks,
            lim,
            "strips",
        )?;
        let frames = Seqs::read(
            &joined(a, tag::FRAMES)?,
            n_frames,
            p.frame_strips as usize,
            last_frame,
            n_strips,
            lim,
            "frames",
        )?;
        Ok(Self { p, symbols, alphabet, block_data, block_at, strips, frames, prologue, epilogue })
    }

    fn block(&self, id: u32, out: &mut [u32; BLOCK]) -> Result<()> {
        let at = self.block_at[id as usize];
        let mut r = BitReader::new(self.block_data[(at >> 40) as usize]);
        r.skip(at & ((1 << 40) - 1));
        let bits = self.alphabet.address_bits();
        if r.bit()? {
            let k = r.get(8)? as usize + 1;
            let mut values = [0u32; BLOCK];
            for v in &mut values[..k] {
                *v = self.alphabet.value(r.get(bits)? as u32)?;
            }
            let idx = width(k as u64);
            for o in out.iter_mut() {
                let i = r.get(idx)? as usize;
                if i >= k {
                    return corrupt("block position refers to a value outside the block");
                }
                *o = values[i];
            }
        } else {
            for o in out.iter_mut() {
                *o = self.alphabet.value(r.get(bits)? as u32)?;
            }
        }
        Ok(())
    }

    /// Symbols of one frame, padding removed, limited to `want` symbols.
    fn frame(&self, id: u32, want: usize, out: &mut Vec<u32>) -> Result<()> {
        out.clear();
        let mut b = [0u32; BLOCK];
        match self.p.image {
            None => {
                for &s in self.frames.get(id) {
                    for &k in self.strips.get(s) {
                        self.block(k, &mut b)?;
                        out.extend_from_slice(&b);
                    }
                }
                if out.len() < want || out.len() - want >= BLOCK {
                    return corrupt("frame has the wrong number of blocks");
                }
                out.truncate(want);
            }
            Some(img) => {
                let (w, h) = (img.width as usize, img.height as usize);
                out.resize(w * h, 0);
                let strips = self.frames.get(id);
                if strips.len() != self.p.frame_strips as usize {
                    return corrupt("incomplete image frame");
                }
                // Strips and blocks outside the picture are not even decoded.
                for (sy, &s) in strips.iter().enumerate().take(h.div_ceil(SIDE)) {
                    let blocks = self.strips.get(s);
                    if blocks.len() != self.p.strip_blocks as usize {
                        return corrupt("incomplete image strip");
                    }
                    for (sx, &k) in blocks.iter().enumerate().take(w.div_ceil(SIDE)) {
                        self.block(k, &mut b)?;
                        let (x0, y0) = (sx * SIDE, sy * SIDE);
                        let n = SIDE.min(w.saturating_sub(x0));
                        for y in 0..SIDE.min(h.saturating_sub(y0)) {
                            if n > 0 {
                                let d = (y0 + y) * w + x0;
                                out[d..d + n].copy_from_slice(&b[y * SIDE..y * SIDE + n]);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Length in bits of the block definition starting at `at`.
fn block_len(data: &[u8], at: u64, bits: u32) -> Result<u64> {
    let mut r = BitReader::new(data);
    r.skip(at);
    Ok(if r.bit()? {
        let k = r.get(8)? + 1;
        9 + k * u64::from(bits) + BLOCK as u64 * u64::from(width(k))
    } else {
        1 + BLOCK as u64 * u64::from(bits)
    })
}

fn joined(a: &Archive, t: u8) -> Result<Vec<u8>> {
    let mut v = Vec::new();
    for s in a.all(t) {
        v.extend_from_slice(s.checked()?);
    }
    Ok(v)
}

pub fn decompress(a: &Archive, lim: &Limits, out: &mut dyn Write, progress: &mut dyn FnMut(u64)) -> Result<()> {
    let prog = Program::parse(a, lim)?;
    let p = &prog.p;
    let mut sha = io::Hasher::default();
    let mut done = 0u64;
    let mut emit = |b: &[u8], sha: &mut io::Hasher| -> Result<()> {
        sha.update(b);
        out.write_all(b)?;
        done += b.len() as u64;
        progress(done);
        Ok(())
    };
    emit(prog.prologue, &mut sha)?;

    let per_frame = p.frame_symbols();
    lim.alloc(per_frame * 8, "frame buffer")?;
    let code = joined(a, tag::PROGRAM)?;
    let mut r = BitReader::new(&code);
    let mask = u32::MAX >> (32 - p.symbol_bits);
    let (mut seen, mut left) = (0u64, prog.symbols);
    let (mut syms, mut bytes) = (Vec::new(), Vec::new());
    let mut shown = None;
    while left > 0 {
        let want = left.min(per_frame) as usize;
        let (id, delta) = if !p.offset_frames {
            (get_ref(&mut r, &mut seen, "program")?, 0)
        } else if !r.bit()? {
            seen += 1;
            (u32::try_from(seen - 1).map_err(|_| Error::Limit("frames".into()))?, 0)
        } else {
            let offset = r.bit()?;
            let id = r.get(width(seen))?;
            if id >= seen {
                return corrupt("program: reference to a later frame");
            }
            (id as u32, if offset { r.get(p.symbol_bits)? as u32 } else { 0 })
        };
        if u64::from(id) * p.frame_strips as u64 >= prog.frames.flat.len() as u64 {
            return corrupt("program: frame is not defined");
        }
        if shown != Some((id, delta, want)) {
            prog.frame(id, want, &mut syms)?;
            if delta != 0 {
                syms.iter_mut().for_each(|s| *s = s.wrapping_add(delta) & mask);
            }
            bytes.clear();
            pack(&syms, p.symbol_bits, &mut bytes);
            shown = Some((id, delta, want));
        }
        emit(&bytes, &mut sha)?;
        left -= want as u64;
    }
    emit(prog.epilogue, &mut sha)?;
    if sha.finish() != a.header.sha256 {
        return Err(Error::Integrity("SHA-256 of the output differs from the original".into()));
    }
    Ok(())
}

pub struct Info {
    pub params: Params,
    pub symbols: u64,
    pub address_bits: u32,
    pub unique_blocks: usize,
    pub unique_strips: usize,
    pub unique_frames: usize,
}

pub fn inspect(a: &Archive, lim: &Limits) -> Result<Info> {
    let g = Program::parse(a, lim)?;
    Ok(Info {
        symbols: g.symbols,
        address_bits: g.alphabet.address_bits(),
        unique_blocks: g.block_at.len(),
        unique_strips: g.strips.flat.len().div_ceil(g.p.strip_blocks as usize),
        unique_frames: g.frames.flat.len().div_ceil(g.p.frame_strips as usize),
        params: g.p,
    })
}
