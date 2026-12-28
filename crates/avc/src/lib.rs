//! Exact recompression of H.264 video. CABAC-coded slices are decoded to their binary decisions,
//! which are coded again with a stronger model. Decompression runs the original arithmetic coder
//! over the same decisions and so restores the original bytes. Nothing is decoded to pictures and
//! nothing is lost; a slice whose bytes would not come back exactly is kept as it is.

mod cabac;
mod headers;
mod model;
mod slice;
mod tables;

pub use headers::{Header, ParameterSets, SliceKind};

use cabac::States;
use headers::{escape, unescape};
use model::{Cx, Model};
use repacore_core::bytes::{Reader, put_uv};
use repacore_core::{Error, Result, corrupt};
use repacore_entropy::arith;
use slice::{Bins, Pictures};

/// A NAL unit inside the data: offset and length without its length prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nal {
    pub at: usize,
    pub len: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub slices: u64,
    pub modelled: u64,
    pub slice_bytes: u64,
    pub modelled_bytes: u64,
}

#[derive(Debug, Default)]
pub struct Encoded {
    /// Positions of the recompressed slices and their trailing bytes.
    pub plan: Vec<u8>,
    /// Everything else, in file order: other bytes and slice headers.
    pub rest: Vec<u8>,
    /// The recompressed decisions.
    pub bins: Vec<u8>,
    pub stats: Stats,
}

/// Decodes a slice and encodes it again, to prove that the original bytes come back.
struct Check<'a> {
    d: cabac::Decoder<'a>,
    e: cabac::Encoder,
}

impl Bins for Check<'_> {
    const MODEL: bool = false;
    #[inline]
    fn bin(&mut self, ctx: usize, _: &Cx) -> bool {
        let b = self.d.bin(ctx);
        self.e.bin(ctx, b);
        b
    }
    #[inline]
    fn bypass(&mut self, _: u32) -> bool {
        let b = self.d.bypass();
        self.e.bypass(b);
        b
    }
    #[inline]
    fn sign(&mut self, _: usize, _: &Cx) -> bool {
        self.bypass(0)
    }
    fn terminate(&mut self) -> bool {
        let b = self.d.terminate();
        self.e.terminate(b);
        b
    }
    fn overrun(&self) -> bool {
        self.d.overrun()
    }
}

struct Squeeze<'a> {
    d: cabac::Decoder<'a>,
    m: &'a mut Model,
    e: &'a mut arith::Encoder,
}

impl Bins for Squeeze<'_> {
    const MODEL: bool = true;
    #[inline]
    fn bin(&mut self, ctx: usize, cx: &Cx) -> bool {
        let p = self.m.p(ctx, self.d.st.0[ctx], cx);
        let b = self.d.bin(ctx);
        self.e.encode(b, p);
        self.m.update(b);
        b
    }
    #[inline]
    fn bypass(&mut self, h: u32) -> bool {
        let b = self.d.bypass();
        self.e.encode(b, self.m.hint(h));
        self.m.update_hint(h, b);
        b
    }
    #[inline]
    fn sign(&mut self, id: usize, cx: &Cx) -> bool {
        let p = self.m.p(id, 0, cx);
        let b = self.d.bypass();
        self.e.encode(b, p);
        self.m.update(b);
        b
    }
    fn terminate(&mut self) -> bool {
        let b = self.d.terminate();
        self.e.encode(b, TERMINATE);
        b
    }
    fn overrun(&self) -> bool {
        self.d.overrun()
    }
}

struct Expand<'a, 'b> {
    d: &'a mut arith::Decoder<'b>,
    m: &'a mut Model,
    e: cabac::Encoder,
}

impl Bins for Expand<'_, '_> {
    const MODEL: bool = true;
    #[inline]
    fn bin(&mut self, ctx: usize, cx: &Cx) -> bool {
        let p = self.m.p(ctx, self.e.st.0[ctx], cx);
        let b = self.d.decode(p);
        self.e.bin(ctx, b);
        self.m.update(b);
        b
    }
    #[inline]
    fn bypass(&mut self, h: u32) -> bool {
        let b = self.d.decode(self.m.hint(h));
        self.m.update_hint(h, b);
        self.e.bypass(b);
        b
    }
    #[inline]
    fn sign(&mut self, id: usize, cx: &Cx) -> bool {
        let p = self.m.p(id, 0, cx);
        let b = self.d.decode(p);
        self.m.update(b);
        self.e.bypass(b);
        b
    }
    fn terminate(&mut self) -> bool {
        let b = self.d.decode(TERMINATE);
        self.e.terminate(b);
        b
    }
    fn overrun(&self) -> bool {
        self.d.exhausted()
    }
}

/// Slices end once in thousands of macroblocks.
const TERMINATE: u32 = 12;
/// More trailing bytes than this mean the slice is not what it seems.
const MAX_TAIL: usize = 64;

/// Recompresses the slices among `nals` (sorted, not overlapping). Each is preceded in `data` by a
/// big-endian length of `prefix` bytes, which is not stored.
pub fn encode(
    data: &[u8],
    nals: &[Nal],
    prefix: usize,
    sets: &ParameterSets,
    progress: &mut dyn FnMut(u64),
) -> Encoded {
    let mut out = Encoded::default();
    let (mut trial, mut pics) = (Pictures::default(), Pictures::default());
    let (mut model, mut coder) = (Model::new(data.len()), arith::Encoder::default());
    let mut done = 0;
    for n in nals {
        let Some(nal) = n.at.checked_add(n.len).and_then(|e| data.get(n.at..e)) else { continue };
        if n.at < done + prefix || !matches!(nal.first().map(|b| b & 31), Some(1 | 5)) {
            continue;
        }
        out.stats.slices += 1;
        out.stats.slice_bytes += n.len as u64;
        let length = &data[n.at - prefix..n.at];
        if length.iter().fold(0, |v, &b| v << 8 | b as usize) != n.len {
            continue;
        }
        let rbsp = unescape(nal);
        let Ok(h) = sets.slice_header(&rbsp) else { continue };
        let Some(body) = rbsp.get(h.bytes..) else { continue };
        let Some((keep, tail)) = verified(&mut trial, &h, &rbsp, body, nal) else {
            // Both passes must go on from the same state.
            trial = pics.clone();
            continue;
        };
        put_uv(&mut out.plan, (n.at - prefix - done) as u64);
        put_uv(&mut out.plan, keep as u64);
        put_uv(&mut out.plan, tail.len() as u64);
        out.plan.extend_from_slice(tail);
        out.rest.extend_from_slice(&data[done..n.at - prefix]);
        out.rest.extend_from_slice(&rbsp[..h.bytes]);
        let mut s = Squeeze { d: cabac::Decoder::new(body, States::new(h.init, h.qp)), m: &mut model, e: &mut coder };
        // The same parse has just succeeded on the same bytes.
        let again = slice::parse(&mut pics, &h, &mut s);
        debug_assert!(again.is_ok());
        done = n.at + n.len;
        out.stats.modelled += 1;
        out.stats.modelled_bytes += n.len as u64;
        progress(n.len as u64);
    }
    out.rest.extend_from_slice(&data[done..]);
    out.bins = coder.finish();
    out
}

/// Bytes of memory that decoding `len` bytes takes, apart from input and output.
pub fn memory(len: usize, sets: &ParameterSets) -> u64 {
    model::memory(len) + slice::memory(sets.largest())
}

/// Returns how many regenerated bytes to drop and what follows instead, if the slice is exact.
fn verified<'a>(
    pics: &mut Pictures,
    h: &Header,
    rbsp: &'a [u8],
    body: &'a [u8],
    nal: &[u8],
) -> Option<(usize, &'a [u8])> {
    let st = States::new(h.init, h.qp);
    let mut c = Check { d: cabac::Decoder::new(body, st.clone()), e: cabac::Encoder::new(st) };
    slice::parse(pics, h, &mut c).ok()?;
    let made = c.e.out;
    let same = made.iter().zip(body).take_while(|(a, b)| a == b).count();
    let (cut, tail) = (made.len() - same, &body[same..]);
    let mut again = Vec::with_capacity(nal.len());
    escape(rbsp, &mut again);
    (tail.len() <= MAX_TAIL && cut <= MAX_TAIL && again == nal).then_some((cut, tail))
}

/// Restores exactly `len` bytes.
pub fn decode(
    plan: &[u8],
    rest: &[u8],
    bins: &[u8],
    prefix: usize,
    sets: &ParameterSets,
    len: usize,
) -> Result<Vec<u8>> {
    let (mut plan, mut rest) = (Reader::new(plan), Reader::new(rest));
    let mut pics = Pictures::default();
    let (mut model, mut coder) = (Model::new(len), arith::Decoder::new(bins));
    let mut out = Vec::with_capacity(len.min(1 << 26));
    while plan.remaining() > 0 {
        let gap = plan.uv_usize()?;
        let (cut, tail) = (plan.uv_usize()?, plan.uv_usize()?);
        // The encoder keeps to this; without it slices could be worked on and then thrown away.
        if cut > MAX_TAIL || tail > MAX_TAIL {
            return corrupt("slice tail");
        }
        let tail = plan.take(tail)?;
        out.extend_from_slice(rest.take(gap)?);
        let h = sets.slice_header(rest.peek())?;
        let mut rbsp = rest.take(h.bytes)?.to_vec();
        let mut e = Expand { d: &mut coder, m: &mut model, e: cabac::Encoder::new(States::new(h.init, h.qp)) };
        slice::parse(&mut pics, &h, &mut e)?;
        let made = e.e.out;
        let keep = made.len().checked_sub(cut).map_or_else(|| corrupt("slice tail"), Ok)?;
        rbsp.extend_from_slice(&made[..keep]);
        rbsp.extend_from_slice(tail);
        let at = out.len();
        out.resize(at + prefix, 0);
        escape(&rbsp, &mut out);
        if out.len() > len {
            return Err(Error::Limit("video data longer than declared".into()));
        }
        let n = (out.len() - at - prefix) as u64;
        out[at..at + prefix].copy_from_slice(&n.to_be_bytes()[8 - prefix..]);
    }
    out.extend_from_slice(rest.take(rest.remaining())?);
    if out.len() == len { Ok(out) } else { corrupt("video data has the wrong length") }
}
