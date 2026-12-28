//! Key processor 41: numbers every distinct block, strip and frame and writes them once.

use crate::source::{Alphabet, Source, split, symbol};
use crate::{BLOCK, FLAG_OFFSET_FRAMES, Params, tag};
use repacore_core::bits::{BitWriter, width};
use repacore_core::bytes::put_uv;
use repacore_core::key::{KeyIndex, hash64};
use repacore_core::krc::{Engine, Header, Mode, Writer};
use repacore_core::{Result, io};
use std::io::{Seek, Write};

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub archive: u64,
    pub alphabet_values: u64,
    pub address_bits: u32,
    pub blocks: u64,
    pub unique_blocks: u64,
    pub strips: u64,
    pub unique_strips: u64,
    pub frames: u64,
    pub unique_frames: u64,
    pub offset_frames: u64,
    pub alphabet_bytes: u64,
    pub block_bytes: u64,
    pub strip_bytes: u64,
    pub frame_bytes: u64,
    pub program_bytes: u64,
    pub literal_bytes: u64,
}

const SECTION_BITS: u64 = 8 * (32 << 20);

/// A reference is one bit for "the next new number", otherwise that number in fixed width.
fn put_ref(w: &mut BitWriter, id: u32, seen: u32) {
    if id == seen {
        w.put(0, 1);
    } else {
        w.put(1, 1);
        w.put(u64::from(id), width(u64::from(seen)));
    }
}

fn put_refs(w: &mut BitWriter, seq: &[u32], seen: &mut u32) {
    for &id in seq {
        put_ref(w, id, *seen);
        *seen = (*seen).max(id + 1);
    }
}

/// Block code: the distinct values of the block plus, per position, which of them stands there;
/// or simply the 256 addresses when that is shorter.
fn put_block(w: &mut BitWriter, b: &[u32; BLOCK], address_bits: u32) {
    let mut distinct = *b;
    distinct.sort_unstable();
    let mut k = 1;
    for i in 1..BLOCK {
        if distinct[i] != distinct[k - 1] {
            distinct[k] = distinct[i];
            k += 1;
        }
    }
    let idx = width(k as u64);
    if 8 + k as u32 * address_bits + BLOCK as u32 * idx < BLOCK as u32 * address_bits {
        w.put(1, 1);
        w.put(k as u64 - 1, 8);
        for &v in &distinct[..k] {
            w.put(u64::from(v), address_bits);
        }
        for v in b {
            let pos = distinct[..k].partition_point(|d| d < v);
            w.put(pos as u64, idx);
        }
    } else {
        w.put(0, 1);
        for &v in b {
            w.put(u64::from(v), address_bits);
        }
    }
}

/// Sequences of lower-level numbers, stored flat.
struct SeqStore {
    index: KeyIndex,
    flat: Vec<u32>,
    ends: Vec<usize>,
}

impl SeqStore {
    fn new(max: usize) -> Self {
        Self { index: KeyIndex::new(max), flat: Vec::new(), ends: vec![0] }
    }

    fn intern(&mut self, seq: &[u32]) -> (u32, bool) {
        let h = seq
            .iter()
            .fold(seq.len() as u64, |h, &v| (h ^ u64::from(v)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23));
        let (flat, ends) = (&self.flat, &self.ends);
        let (id, new) = self.index.intern(h, |c| flat[ends[c as usize]..ends[c as usize + 1]] == *seq);
        if new {
            self.flat.extend_from_slice(seq);
            self.ends.push(self.flat.len());
        }
        (id, new)
    }
}

pub fn compress<W: Write + Seek>(
    data: &[u8],
    p: &Params,
    out: W,
    progress: &mut dyn FnMut(u64, &Stats),
) -> Result<(W, Stats)> {
    p.validate()?;
    let (prologue, body, epilogue, symbols) = split(data, p)?;
    let sha256 = io::sha256(data);
    let mut st = Stats::default();
    let mut w = Writer::new(out)?;

    // Memory 30: reference memory of elementary values.
    let alphabet = Alphabet::scan(body, p.symbol_bits, symbols);
    st.address_bits = alphabet.address_bits();
    if let Alphabet::Table { values, .. } = &alphabet {
        let mut t = BitWriter::default();
        for &v in values {
            t.put(u64::from(v), p.symbol_bits);
        }
        st.alphabet_values = values.len() as u64;
        let t = t.finish();
        w.section(tag::ALPHABET, &t)?;
        st.alphabet_bytes = t.len() as u64;
    }

    let src = Source { body, p, symbols };
    let total = src.blocks();
    let mut blocks = KeyIndex::new(p.max_index);
    let mut first_at: Vec<u64> = Vec::new();
    let mut strips = SeqStore::new(p.max_index);
    let mut frames = SeqStore::new(p.max_index);
    let (mut bw, mut sw, mut fw, mut pw) =
        (BitWriter::default(), BitWriter::default(), BitWriter::default(), BitWriter::default());
    let mut offsets = OffsetFrames::new(p, body, symbols);

    let (mut cur, mut old) = ([0u32; BLOCK], [0u32; BLOCK]);
    let per_strip = u64::from(p.strip_blocks);
    let per_frame = p.frame_blocks() as u64;
    let (mut seen_blocks, mut seen_strips) = (0, 0);
    let mut n = 0;
    while n < total {
        let frame_end = (n + per_frame).min(total);
        let frame_no = n / per_frame;
        if let Some((id, delta)) = offsets.find(frame_no) {
            pw.put(0b11, 2);
            pw.put(u64::from(id), width(frames.index.len() as u64));
            pw.put(u64::from(delta), p.symbol_bits);
            st.offset_frames += 1;
            n = frame_end;
            continue;
        }
        let mut frame = Vec::with_capacity(p.frame_strips as usize);
        while n < frame_end {
            let strip_end = (n + per_strip).min(frame_end);
            let mut strip = Vec::with_capacity(per_strip as usize);
            for b in n..strip_end {
                // Memories 31 to 34: load, compare with what is known, store once.
                src.load(b, &alphabet, &mut cur);
                let h = hash_block(&cur);
                let (id, new) = blocks.intern(h, |c| {
                    src.load(first_at[c as usize], &alphabet, &mut old);
                    old == cur
                });
                if new {
                    first_at.push(b);
                    put_block(&mut bw, &cur, st.address_bits);
                    if bw.bit_len() >= SECTION_BITS {
                        let s = std::mem::take(&mut bw).finish();
                        st.block_bytes += s.len() as u64;
                        w.section(tag::BLOCKS, &s)?;
                    }
                }
                strip.push(id);
            }
            st.blocks += strip.len() as u64;
            n = strip_end;
            // Memories 35 and 36.
            let (id, new) = strips.intern(&strip);
            if new {
                put_refs(&mut sw, &strip, &mut seen_blocks);
            }
            st.strips += 1;
            frame.push(id);
        }
        // Memories 37 and 38.
        let frames_before = frames.index.len() as u32;
        let (id, new) = frames.intern(&frame);
        if new {
            put_refs(&mut fw, &frame, &mut seen_strips);
            offsets.add(frame_no, id);
        }
        // Memory 40: the programme is the sequence of frame numbers.
        if p.offset_frames && !new {
            pw.put(0b10, 2);
            pw.put(u64::from(id), width(u64::from(frames_before)));
        } else {
            put_ref(&mut pw, id, frames_before);
        }
        st.frames += 1;
        st.unique_blocks = blocks.len() as u64;
        st.unique_strips = strips.index.len() as u64;
        st.unique_frames = frames.index.len() as u64;
        progress((n * BLOCK as u64 * u64::from(p.symbol_bits) / 8).min(body.len() as u64), &st);
    }
    st.frames += st.offset_frames;

    let mut emit = |t: u8, s: Vec<u8>| -> Result<u64> {
        if !s.is_empty() {
            w.section(t, &s)?;
        }
        Ok(s.len() as u64)
    };
    st.block_bytes += emit(tag::BLOCKS, bw.finish())?;
    st.strip_bytes = emit(tag::STRIPS, sw.finish())?;
    st.frame_bytes = emit(tag::FRAMES, fw.finish())?;
    st.program_bytes = emit(tag::PROGRAM, pw.finish())?;
    st.literal_bytes = emit(tag::PROLOGUE, prologue.to_vec())? + emit(tag::EPILOGUE, epilogue.to_vec())?;

    let mut h = Vec::new();
    for v in [
        u64::from(p.symbol_bits),
        u64::from(p.strip_blocks),
        u64::from(p.frame_strips),
        p.image.map_or(0, |i| u64::from(i.width)),
        p.image.map_or(0, |i| u64::from(i.height)),
        symbols,
        blocks.len() as u64,
        strips.index.len() as u64,
        frames.index.len() as u64,
        st.alphabet_values,
    ] {
        put_uv(&mut h, v);
    }
    w.section(tag::PARAMS, &h)?;
    let header = Header {
        engine: Engine::Classic,
        mode: Mode::Standalone,
        flags: if p.offset_frames { FLAG_OFFSET_FRAMES } else { 0 },
        engine_version: 1,
        original_size: data.len() as u64,
        sha256,
    };
    let (out, total) = w.finish(&header)?;
    st.archive = total;
    Ok((out, st))
}

fn hash_block(b: &[u32; BLOCK]) -> u64 {
    let mut bytes = [0u8; BLOCK * 4];
    for (d, s) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(b) {
        d.copy_from_slice(&s.to_le_bytes());
    }
    hash64(&bytes)
}

/// Optional rule of NL1005930C2: finds an earlier frame that differs by one constant.
struct OffsetFrames<'a> {
    on: bool,
    body: &'a [u8],
    bits: u32,
    len: u64,
    symbols: u64,
    index: KeyIndex,
    entries: Vec<(u64, u32)>,
}

impl<'a> OffsetFrames<'a> {
    fn new(p: &Params, body: &'a [u8], symbols: u64) -> Self {
        Self {
            on: p.offset_frames,
            body,
            bits: p.symbol_bits,
            len: p.frame_symbols(),
            symbols,
            index: KeyIndex::new(p.max_index),
            entries: Vec::new(),
        }
    }

    fn normalised(&self, frame: u64) -> impl Iterator<Item = u32> {
        let (start, bits, body) = ((frame * self.len) as usize, self.bits, self.body);
        let mask = u32::MAX >> (32 - bits);
        let base = symbol(body, bits, start);
        (start..start + self.len as usize).map(move |i| symbol(body, bits, i).wrapping_sub(base) & mask)
    }

    fn hash(&self, frame: u64) -> u64 {
        self.normalised(frame).fold(1, |h, v| (h ^ u64::from(v)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23))
    }

    fn whole(&self, frame: u64) -> bool {
        self.on && (frame + 1) * self.len <= self.symbols
    }

    fn find(&self, frame: u64) -> Option<(u32, u32)> {
        if !self.whole(frame) {
            return None;
        }
        let hit = self
            .index
            .find(self.hash(frame), |c| self.normalised(self.entries[c as usize].0).eq(self.normalised(frame)))?;
        let (earlier, id) = self.entries[hit as usize];
        let first = |f: u64| symbol(self.body, self.bits, (f * self.len) as usize);
        let delta = first(frame).wrapping_sub(first(earlier)) & (u32::MAX >> (32 - self.bits));
        (delta != 0).then_some((id, delta))
    }

    fn add(&mut self, frame: u64, id: u32) {
        if self.whole(frame) {
            self.index.intern(self.hash(frame), |_| false);
            self.entries.push((frame, id));
        }
    }
}
